#[derive(Debug, PartialEq)]
pub enum VdfValue {
    Scalar(String),
    Object(Vec<(String, VdfValue)>),
}

#[derive(Debug, PartialEq)]
enum Token {
    Open,
    Close,
    Atom(String),
}

struct Parser<'a> {
    input: &'a [u8],
    position: usize,
}

pub fn parse(input: &str) -> Result<VdfValue, String> {
    let input = input.strip_prefix('\u{feff}').unwrap_or(input);
    let mut parser = Parser {
        input: input.as_bytes(),
        position: 0,
    };
    let object = parser.parse_object(false)?;
    if parser.next_token()?.is_some() {
        return Err("unexpected content after the VDF object".to_owned());
    }
    Ok(VdfValue::Object(object))
}

impl Parser<'_> {
    fn parse_object(&mut self, nested: bool) -> Result<Vec<(String, VdfValue)>, String> {
        let mut values = Vec::new();
        loop {
            match self.next_token()? {
                None if nested => return Err("unterminated VDF object".to_owned()),
                None => return Ok(values),
                Some(Token::Close) if nested => return Ok(values),
                Some(Token::Close) => return Err("unexpected closing brace in VDF".to_owned()),
                Some(Token::Open) => return Err("VDF object is missing a key".to_owned()),
                Some(Token::Atom(key)) => {
                    let value = match self.next_token()? {
                        Some(Token::Atom(value)) => VdfValue::Scalar(value),
                        Some(Token::Open) => VdfValue::Object(self.parse_object(true)?),
                        Some(Token::Close) | None => {
                            return Err(format!("VDF key '{key}' has no value"));
                        }
                    };
                    values.push((key, value));
                }
            }
        }
    }

    fn next_token(&mut self) -> Result<Option<Token>, String> {
        self.skip_whitespace_and_comments();
        let Some(byte) = self.input.get(self.position).copied() else {
            return Ok(None);
        };

        match byte {
            b'{' => {
                self.position += 1;
                Ok(Some(Token::Open))
            }
            b'}' => {
                self.position += 1;
                Ok(Some(Token::Close))
            }
            b'"' => self.parse_quoted().map(|value| Some(Token::Atom(value))),
            _ => self.parse_bare().map(|value| Some(Token::Atom(value))),
        }
    }

    fn parse_quoted(&mut self) -> Result<String, String> {
        self.position += 1;
        let mut value = Vec::new();
        while let Some(byte) = self.input.get(self.position).copied() {
            match byte {
                b'"' => {
                    self.position += 1;
                    return Ok(String::from_utf8_lossy(&value).into_owned());
                }
                b'\\' if self.position + 1 < self.input.len() => {
                    let next = self.input[self.position + 1];
                    match next {
                        b'\\' | b'"' => {
                            value.push(next);
                            self.position += 2;
                        }
                        b'n' => {
                            value.push(b'\n');
                            self.position += 2;
                        }
                        b't' => {
                            value.push(b'\t');
                            self.position += 2;
                        }
                        _ => {
                            value.push(byte);
                            self.position += 1;
                        }
                    }
                }
                _ => {
                    value.push(byte);
                    self.position += 1;
                }
            }
        }
        Err("unterminated quoted VDF value".to_owned())
    }

    fn parse_bare(&mut self) -> Result<String, String> {
        let start = self.position;
        while let Some(byte) = self.input.get(self.position).copied() {
            if byte.is_ascii_whitespace() || byte == b'{' || byte == b'}' {
                break;
            }
            self.position += 1;
        }
        if start == self.position {
            return Err("invalid VDF token".to_owned());
        }
        Ok(String::from_utf8_lossy(&self.input[start..self.position]).into_owned())
    }

    fn skip_whitespace_and_comments(&mut self) {
        loop {
            while self
                .input
                .get(self.position)
                .is_some_and(u8::is_ascii_whitespace)
            {
                self.position += 1;
            }
            if self
                .input
                .get(self.position..self.position + 2)
                .is_some_and(|value| value == b"//")
            {
                while self
                    .input
                    .get(self.position)
                    .is_some_and(|byte| *byte != b'\n')
                {
                    self.position += 1;
                }
                continue;
            }
            break;
        }
    }
}

pub fn field<'a>(object: &'a VdfValue, key: &str) -> Option<&'a VdfValue> {
    let VdfValue::Object(values) = object else {
        return None;
    };
    values
        .iter()
        .find(|(candidate, _)| candidate.eq_ignore_ascii_case(key))
        .map(|(_, value)| value)
}

pub fn scalar(value: &VdfValue) -> Option<&str> {
    match value {
        VdfValue::Scalar(value) => Some(value),
        VdfValue::Object(_) => None,
    }
}

pub fn steam_library_paths(contents: &str) -> Result<Vec<PathBuf>, String> {
    let document = parse(contents)?;
    let folders = field(&document, "libraryfolders")
        .ok_or_else(|| "the libraryfolders object is missing".to_owned())?;
    let VdfValue::Object(entries) = folders else {
        return Err("the libraryfolders entry is not an object".to_owned());
    };

    let mut paths = Vec::new();
    for (key, value) in entries {
        if !key.chars().all(|character| character.is_ascii_digit()) {
            continue;
        }
        let path = match value {
            VdfValue::Scalar(path) => Some(path.as_str()),
            VdfValue::Object(_) => field(value, "path").and_then(scalar),
        };
        if let Some(path) = path.filter(|path| !path.is_empty()) {
            paths.push(PathBuf::from(path));
        }
    }
    Ok(paths)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::{field, parse, scalar, steam_library_paths, VdfValue};

    #[test]
    fn parses_nested_objects_comments_and_windows_path_escapes() {
        let document = parse(
            "// comment\n\"libraryfolders\" { \"1\" { \"path\" \"C:\\\\Games\\\\Steam Library\" } }",
        )
        .expect("valid VDF should parse");
        let library_folders = field(&document, "libraryfolders").expect("libraryfolders exists");
        let library = field(library_folders, "1").expect("library entry exists");
        assert_eq!(
            scalar(field(library, "path").expect("path exists")),
            Some("C:\\Games\\Steam Library")
        );
    }

    #[test]
    fn rejects_unclosed_vdf_objects() {
        assert!(parse("\"root\" { \"key\" \"value\"").is_err());
        assert_eq!(
            parse("\"key\" \"value\"").expect("flat object parses"),
            VdfValue::Object(vec![(
                "key".to_owned(),
                VdfValue::Scalar("value".to_owned())
            )])
        );
    }

    #[test]
    fn reads_current_and_legacy_steam_library_entries() {
        let contents = "\"libraryfolders\" { \"0\" { \"path\" \"C:\\\\Steam\" } \"1\" \"D:\\\\Steam Library\" }";
        let paths = steam_library_paths(contents).expect("Steam library paths should parse");

        assert_eq!(
            paths,
            vec![
                PathBuf::from("C:\\Steam"),
                PathBuf::from("D:\\Steam Library")
            ]
        );
    }
}
use std::path::PathBuf;
