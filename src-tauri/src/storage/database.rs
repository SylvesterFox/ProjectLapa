use std::{path::Path, time::Duration};

use rusqlite::{Connection, OptionalExtension, Transaction};
use thiserror::Error;

const CURRENT_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Error)]
pub enum StorageError {
    #[error("could not access application database: {0}")]
    Sql(#[from] rusqlite::Error),
    #[error("database schema version {found} is newer than supported version {supported}")]
    UnsupportedSchema { found: u32, supported: u32 },
}

pub fn open(path: &Path) -> Result<Connection, StorageError> {
    let connection = Connection::open(path)?;
    connection.busy_timeout(Duration::from_secs(5))?;
    connection.pragma_update(None, "foreign_keys", "ON")?;
    Ok(connection)
}

pub fn initialize(path: &Path) -> Result<u32, StorageError> {
    let mut connection = open(path)?;

    let schema_version: u32 =
        connection.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if schema_version > CURRENT_SCHEMA_VERSION {
        return Err(StorageError::UnsupportedSchema {
            found: schema_version,
            supported: CURRENT_SCHEMA_VERSION,
        });
    }
    if schema_version < CURRENT_SCHEMA_VERSION {
        let transaction = connection.transaction()?;
        apply_initial_migration(&transaction)?;
        transaction.pragma_update(None, "user_version", i64::from(CURRENT_SCHEMA_VERSION))?;
        transaction.commit()?;
    }

    Ok(CURRENT_SCHEMA_VERSION)
}

pub fn read_setting(connection: &Connection, key: &str) -> Result<Option<String>, StorageError> {
    connection
        .query_row("SELECT value FROM settings WHERE key = ?1", [key], |row| {
            row.get(0)
        })
        .optional()
        .map_err(StorageError::from)
}

pub fn write_setting(
    connection: &mut Connection,
    key: &str,
    value: &str,
) -> Result<(), StorageError> {
    let transaction = connection.transaction()?;
    transaction.execute(
        "INSERT INTO settings (key, value, updated_at) VALUES (?1, ?2, CURRENT_TIMESTAMP)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = CURRENT_TIMESTAMP",
        (key, value),
    )?;
    transaction.commit()?;
    Ok(())
}

fn apply_initial_migration(transaction: &Transaction<'_>) -> Result<(), rusqlite::Error> {
    transaction.execute_batch(include_str!("migrations/001_initial.sql"))
}

#[cfg(test)]
mod tests {
    use super::{initialize, open, read_setting, write_setting};

    #[test]
    fn initializes_schema_and_persists_language_setting() {
        let directory = tempfile::tempdir().expect("temporary directory should be available");
        let path = directory.path().join("unknown.sqlite3");

        assert_eq!(
            initialize(&path).expect("initial migration should apply"),
            1
        );
        let mut connection = open(&path).expect("database should open");
        write_setting(&mut connection, "language", "ru").expect("setting should persist");

        assert_eq!(
            read_setting(&connection, "language").expect("setting should be readable"),
            Some("ru".to_owned())
        );
    }
}
