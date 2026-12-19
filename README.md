# ProjectLapa / CU Mod Manager

Desktop-приложение для безопасного управления модификациями **Casualties: Unknown**. Backend написан на Rust, интерфейс — React + TypeScript, desktop-слой — Tauri 2, локальные метаданные хранятся в SQLite.

## Текущий этап

Реализованы основа приложения, этапы 2–5 — обнаружение игры, Mod Loader, импорт модов, каталог загрузок и профили сборок:

- поиск установленного Steam и его библиотек;
- поиск игры по Steam App ID `4576490` и проверка `CasualtiesUnknown.exe`;
- выбор папки игры через системный диалог;
- проверка выбранного пути в Rust и сохранение в SQLite;
- отображение сохранённого пути и его текущей валидности;
- интерфейс на английском и русском;
- определение Mono/IL2CPP, архитектуры PE-файла и версии Unity по локальным файлам;
- обнаружение BepInEx, проверка обязательных файлов, контрольных сумм и журнала;
- подготовка и предварительный просмотр официального BepInEx 5.4.23.6 x64;
- безопасная установка, обновление управляемой версии и удаление с резервными копиями;
- проверка локальных ZIP-архивов, просмотр состава и безопасный импорт в изолированную библиотеку;
- каталог популярных модов с автоматической загрузкой Casualties Together из GitHub Releases после проверки SHA-256;
- добавление загруженного мода в выбранный профиль без запуска DLL;
- вкладка Nexus Mods с поисковой заглушкой, которая не отправляет запросы и не показывает вымышленные результаты;
- поиск и фильтрация модов, переключение их состояния независимо для каждого профиля, безопасное удаление из библиотеки;
- создание, копирование, переименование, удаление и активация профилей;
- транзакционное применение активной сборки в выделенную папку `BepInEx/plugins/UNKNOWN-CU` с SHA-256, журналом восстановления и резервной копией предыдущего набора.

Поиск использует локальные Steam-манифесты. Найденная установка не сохраняется автоматически: пользователь выбирает её в результатах. При ручном выборе путь принимается только если в папке найден исполняемый файл игры. Имя файла и App ID сверены с [данными Steam](https://store.steampowered.com/app/4576490/Casualties_Unknown/) и [конфигурацией SteamDB](https://steamdb.info/app/4576490/config/).

Раздел загрузчиков работает с локальными файлами игры. Установка доступна только для подтверждённого Mono x64 runtime. Архив загружается с [официального релиза BepInEx](https://github.com/BepInEx/BepInEx/releases/tag/v5.4.23.6), сверяется по SHA-256, а список файлов и конфликты показываются до подтверждения. Файлы вне управления UNKNOWN не перезаписываются. Обновление и удаление проверяют хеши, сохраняют резервные копии в данных приложения и откатывают неудачные транзакции. Неизвестная или изменённая установка BepInEx не удаляется автоматически.

Пакет загрузчика закреплён на версии 5.4.23.6; автоматическая проверка новых версий BepInEx пока не подключена. Каталог загрузок пока содержит один официальный GitHub-релиз Casualties Together; Nexus Mods показан как заглушка без авторизации и поиска. В профиль попадают только DLL из папки плагинов — BepInEx patcher автообновления намеренно не входит. Экспорт/импорт сборок и запуск игры ещё не подключены. Загруженные архивы не запускаются. Переключение профиля меняет только выбор в базе, а файлы игры обновляются отдельно кнопкой применения активной сборки. Приложение управляет только своей папкой `UNKNOWN-CU`, сохраняя остальные папки плагинов. Применяйте сборку при закрытой игре. Загрузчик и менеджер не запускают игру автоматически для генерации конфигураций и логов.

## Сборка и запуск на Windows

Установите Node.js LTS, Rust с MSVC toolchain и Microsoft C++ Build Tools с workload **Desktop development with C++**. Для Tauri также нужен Microsoft Edge WebView2 Runtime. Подробные требования приведены в [официальной документации Tauri 2](https://v2.tauri.app/start/prerequisites/).

Из корневой папки проекта выполните:

```powershell
npm install
npm run tauri dev
```

Команды сборки и проверок:

```powershell
npm run build
cargo check --manifest-path src-tauri/Cargo.toml
cargo test --manifest-path src-tauri/Cargo.toml
npm run tauri build
```

`npm run build` проверяет TypeScript и собирает frontend. `cargo test` запускает Rust-тесты. `npm run tauri build` собирает Windows-пакеты MSI и NSIS, указанные в `src-tauri/tauri.conf.json`. Результаты Tauri помещает в `src-tauri/target/release/bundle/`.

Для локальной портативной сборки сначала соберите frontend, затем выполните в Windows PowerShell:

```powershell
npm ci
npm run build
cargo build --manifest-path src-tauri/Cargo.toml --bin unknown-cu-mod-manager --release --features portable --target-dir src-tauri/target/portable
New-Item -ItemType Directory -Force portable-package | Out-Null
Copy-Item src-tauri/target/portable/release/unknown-cu-mod-manager.exe portable-package/UNKNOWN-CU-Portable.exe
@(
  "UNKNOWN / CU Mod Manager - portable build"
  "Extract this folder and run UNKNOWN-CU-Portable.exe. Keep portable-data beside the executable."
  "Microsoft Edge WebView2 Runtime must already be available in Windows."
) | Set-Content -Encoding utf8 portable-package/README.txt
Compress-Archive -Path portable-package/* -DestinationPath unknown-cu-portable.zip -Force
```

Распакуйте ZIP и запускайте `UNKNOWN-CU-Portable.exe` из этой папки. Приложение создаст рядом `portable-data` и будет хранить там базу, профили, моды, кэш, резервные копии и логи. Для обновления заменяйте EXE, сохраняя `portable-data`; вся папка должна быть доступна для записи. Портативный архив не устанавливает WebView2: в Windows должен быть доступен [Microsoft Edge WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/).

Для запуска только frontend в браузере используйте `npm run dev`. Поиск Steam, системный диалог папки и локальная база работают только внутри Tauri-приложения.

## Автоматическая сборка GitHub Actions

Workflow [.github/workflows/windows-build.yml](.github/workflows/windows-build.yml) запускается после каждого push в `main`, для pull request в `main` и вручную через **Actions → Windows Build → Run workflow**. Он проверяет frontend и Rust, запускает Rust-тесты и собирает Windows установщики MSI и NSIS, а также портативный ZIP. При push в `main` workflow создаёт prerelease с тегом `main-<commit>` и прикладывает к нему все три варианта. Скачать их можно со страницы **Releases**, выбрав последний prerelease. CI artifact `unknown-cu-windows-<commit>` также доступен в запуске workflow 14 дней. Pull request и ручные запуски не публикуют релиз.

## Сборка на Linux

Лог `x86_64-unknown-linux-gnu` означает, что Cargo собирает Linux-версию приложения. Для разработки на Ubuntu/Debian установите системные библиотеки Tauri и `pkg-config`:

```bash
sudo apt update
sudo apt install pkg-config libglib2.0-dev libwebkit2gtk-4.1-dev build-essential curl wget file libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev
```

Проверьте, что GLib виден через pkg-config, затем запускайте `npm install` и `npm run tauri dev`:

```bash
pkg-config --modversion glib-2.0
pkg-config --modversion gobject-2.0
npm install
npm run tauri dev
```

Список пакетов для Ubuntu/Debian и других дистрибутивов приведён в [официальных требованиях Tauri для Linux](https://v2.tauri.app/start/prerequisites/#linux). Linux-сборка создаёт Linux-приложение; MSI/NSIS следует собирать в Windows-среде.

## Документация разработчика

В [docs/DEVELOPMENT_RU.md](docs/DEVELOPMENT_RU.md) описаны структура проекта, устройство обнаружения игры, добавление команд, миграций и переводов, а также порядок дальнейшей разработки. [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) описывает границы frontend, Rust-команд и хранения данных. Порядок ручного добавления карточек каталога описан в [docs/POPULAR_MODS_RU.md](docs/POPULAR_MODS_RU.md).
