# Scopefield

[Read in English](README.md)

Scopefield — приложение для GNOME для USB-микроскопов и других камер Video4Linux. Предпросмотр и управление съёмкой находятся в одном окне.

Камеру и режим захвата можно менять без перезапуска. Фото сохраняются в PNG в полном разрешении. Снимок также можно сделать через <kbd>Ctrl</kbd>+<kbd>S</kbd>. По умолчанию фото попадают в подпапку `Scopefield` системной папки изображений.

## Запуск из исходников

Нужны Rust 1.92 или новее, пакеты разработки для GTK 4.12+, Libadwaita 1.5+ и GStreamer 1.22+, а также libclang и заголовки Linux для сборки привязок V4L2. GStreamer использует плагины GTK 4 (`gtk4paintablesink`), Video4Linux, JPEG и базовые плагины.

```sh
cargo run --locked
```

Для проверки без камеры передай `--test-source` после `--`.

```sh
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
```

[Документация разработки](docs/README.md)
