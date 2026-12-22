# Scopefield

[Read in English](README.md)

Scopefield — приложение для GNOME для USB-микроскопов и других камер Video4Linux. Предпросмотр и управление съёмкой находятся в одном окне.

Камеру и режим захвата можно менять без перезапуска. Фото сохраняются в PNG в полном разрешении. <kbd>Ctrl</kbd>+<kbd>S</kbd> делает снимок, <kbd>Ctrl</kbd>+<kbd>R</kbd> запускает или останавливает запись. Во время записи можно делать снимки. По умолчанию файлы попадают в подпапки `Scopefield` системных папок изображений и видео.

В разделе «Запись» на боковой панели можно выбрать WebM, Matroska или MP4, кодеки видео и звука, микрофон или системный аудиовход. По умолчанию видео пишется в WebM с VP8 без звука. Каждый профиль запоминает параметры записи.

Профили съёмки переключаются в заголовке окна. В настройках можно выбрать тему, язык, папки для съёмки и схему имён файлов.

Для поддерживаемых кнопок на кабеле можно назначить действия на одиночное, двойное и долгое нажатия. Приложение умеет определить код кнопки для выбранной камеры.

## Запуск из исходников

Нужны Rust 1.92 или новее, пакеты разработки для GTK 4.12+, Libadwaita 1.5+ и GStreamer 1.22+, а также libclang и заголовки Linux для сборки привязок V4L2. GStreamer использует плагины GTK 4 (`gtk4paintablesink`), Video4Linux, JPEG, VP8, WebM и базовые плагины.

Доступность форматов и кодеков зависит от установленных плагинов GStreamer. Для MP4 с H.264 и AAC нужны плагины с `mp4mux`, `x264enc` или `openh264enc` вместе с `h264parse`, а также `avenc_aac` или `voaacenc`. Аудиовход использует плагин PulseAudio (`pulsesrc`), в том числе в PipeWire с `pipewire-pulse`.

```sh
cargo run --locked
```

Для проверки с тестовой камерой и аудиовходом передай `--test-source` после `--`.

```sh
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
```

## Установка в меню GNOME

Установи программу в каталог из `PATH` сеанса GNOME и добавь ярлык. В примере используется `~/.local/bin`.

```sh
cargo build --release --locked
install -Dm755 target/release/scopefield "$HOME/.local/bin/scopefield"
install -Dm644 data/io.github.michaelbrylevskii.Scopefield.desktop \
  "${XDG_DATA_HOME:-$HOME/.local/share}/applications/io.github.michaelbrylevskii.Scopefield.desktop"
```

[Документация разработки](docs/README.md)
