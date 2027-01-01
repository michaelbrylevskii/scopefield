<div align="center">

<img src="data/icons/io.github.michaelbrylevskii.Scopefield.png" alt="" width="112">

# Scopefield

**Приложение GNOME для USB-микроскопов**

[**Скачать**](https://github.com/michaelbrylevskii/scopefield/releases/latest) · [English](README.md) · [Документация](docs/README.md)

</div>

## Возможности

- **Предпросмотр и настройки камеры** в одном окне. Меняй камеру, разрешение и частоту кадров на ходу. Настраивай экспозицию, фокус и баланс белого, если камера это поддерживает.
- **Фото и видео.** Сохраняй PNG или JPEG в полном разрешении, в том числе во время записи видео. Записывай WebM, MP4 или Matroska с выбранным аудиовходом.
- **Профили** запоминают камеру, режим съёмки, настройки изображения, кодеки, аудиовход и действия затвора.
- **Кнопка на кабеле.** Назначай действия для одиночного, двойного и долгого нажатия на совместимых камерах.
- **Английский и русский**, светлая и тёмная темы, отдельные папки для фото и видео, выбор схемы имён файлов.

<kbd>Ctrl</kbd>+<kbd>S</kbd> делает снимок, <kbd>Ctrl</kbd>+<kbd>R</kbd> запускает или останавливает запись. Чтобы сохранить профиль, нажми кнопку сохранения рядом со списком или <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>S</kbd>. Кнопка со списком открывает управление профилями. Шестерёнка открывает настройки приложения.

## Скачать

В последнем релизе есть пакеты для **x86_64 и ARM64** и файл контрольных сумм `SHA256SUMS`. [Релизы на GitHub](https://github.com/michaelbrylevskii/scopefield/releases/latest)

| Пакет | Установка |
| --- | --- |
| Flatpak | Подключи [Flathub](https://flathub.org/setup) для среды GNOME и выполни `flatpak install --user ./Scopefield-<version>-<arch>.flatpak`. |
| DEB | В Ubuntu 24.04 или новее выполни `sudo apt install ./scopefield-<version>-<arch>.deb`. В Ubuntu архитектуры называются `amd64` и `arm64`. |
| RPM | В Fedora 44 или новее выполни `sudo dnf install ./scopefield-<version>-1.fc44.<arch>.rpm`. |
| AppImage | Сделай файл исполняемым и запусти. Если FUSE недоступен, передай `--appimage-extract-and-run`. Образ использует системные библиотеки и плагины из списка ниже. Требуется glibc 2.39 или новее. |

Приложению нужен доступ на чтение к камере и, для кнопки на кабеле, к соответствующему устройству ввода Linux. Доступность кнопки видна в разделе «Затвор».

## Системные библиотеки и кодеки

Для нативных сборок нужны GTK 4.12+, Libadwaita 1.5+ и GStreamer 1.22+. Установи наборы плагинов GStreamer base и good для V4L2, JPEG, VP8 и WebM. Для аудиовхода нужен плагин PulseAudio, в том числе при использовании PipeWire с `pipewire-pulse`. Если доступен `gtk4paintablesink`, Scopefield использует его для предпросмотра.

Список доступных кодеков виден в боковой панели. Для H.264 нужны `h264parse` и `x264enc` или `openh264enc`. Для H.265 нужны `x265enc` и `h265parse`. Для AAC нужны `avenc_aac` или `voaacenc`. Flatpak использует плагины из среды GNOME.

## Разработка и лицензия

Для сборки нужны Rust 1.92+, пакеты разработки GTK, Libadwaita и GStreamer, `glib-compile-resources`, libclang и заголовки Linux для пользовательского пространства.

```sh
cargo run --locked -- --test-source
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
```

Чтобы добавить ярлык в меню GNOME, выполни `cargo build --release --locked`, затем `sh packaging/install.sh "$PWD/target/release/scopefield" "$HOME/.local" "${XDG_DATA_HOME:-$HOME/.local/share}"`.

[Документация разработки](docs/README.md) · [Лицензия MIT](LICENSE) · [Лицензии зависимостей](THIRD_PARTY_NOTICES.txt)
