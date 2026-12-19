# UNKNOWN / CU Mod Manager

Desktop-приложение для безопасного управления модификациями **Casualties: Unknown**. Backend написан на Rust, интерфейс — React + TypeScript, desktop-слой — Tauri 2, локальные метаданные хранятся в SQLite.

## Текущий этап

Реализованы основа приложения и этап 2 — обнаружение игры:

- поиск установленного Steam и его библиотек;
- поиск игры по Steam App ID `4576490` и проверка `CasualtiesUnknown.exe`;
- выбор папки игры через системный диалог;
- проверка выбранного пути в Rust и сохранение в SQLite;
- отображение сохранённого пути и его текущей валидности;
- интерфейс на английском и русском.

Поиск использует локальные Steam-манифесты. Найденная установка не сохраняется автоматически: пользователь выбирает её в результатах. При ручном выборе путь принимается только если в папке найден исполняемый файл игры. Имя файла и App ID сверены с [данными Steam](https://store.steampowered.com/app/4576490/Casualties_Unknown/) и [конфигурацией SteamDB](https://steamdb.info/app/4576490/config/).

Разделы модов, загрузчиков и профилей пока показывают, что соответствующие функции не подключены. Они не используют демонстрационные данные.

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
cargo test --manifest-path src-tauri/Cargo.toml
npm run tauri build
```

`npm run build` проверяет TypeScript и собирает frontend. `cargo test` запускает Rust-тесты. `npm run tauri build` собирает Windows-пакеты MSI и NSIS, указанные в `src-tauri/tauri.conf.json`. Результаты Tauri помещает в `src-tauri/target/release/bundle/`.

Для запуска только frontend в браузере используйте `npm run dev`. Поиск Steam, системный диалог папки и локальная база работают только внутри Tauri-приложения.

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

В [docs/DEVELOPMENT_RU.md](docs/DEVELOPMENT_RU.md) описаны структура проекта, устройство обнаружения игры, добавление команд, миграций и переводов, а также порядок дальнейшей разработки. [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) описывает границы frontend, Rust-команд и хранения данных.
