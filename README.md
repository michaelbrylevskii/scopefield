<div align="center">

<img src="data/icons/io.github.michaelbrylevskii.Scopefield.png" alt="" width="112">

# Scopefield

**A GNOME camera for USB microscopes**

[**Download**](https://github.com/michaelbrylevskii/scopefield/releases/latest) · [Русский](README.ru.md) · [Developer docs](docs/README.md)

</div>

## Features

- **Live view and camera controls** in one window. Switch cameras, resolution and frame rate while the app is open. Adjust exposure, focus and white balance when the camera supports them.
- **Photos and video.** Save full-resolution PNG or JPEG photos, including during recording. Record WebM, MP4 or Matroska with a selectable audio input.
- **Profiles** remember the camera, capture mode, image adjustments, codecs, audio input and shutter actions.
- **USB shutter buttons.** Assign photo and video actions to single, double and long presses on supported devices.
- **English and Russian**, light and dark themes, separate capture folders, and configurable filenames.

Press <kbd>Ctrl</kbd>+<kbd>S</kbd> for a photo or <kbd>Ctrl</kbd>+<kbd>R</kbd> to start or stop recording. Save profile changes with the button next to the profile selector or press <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>S</kbd>. Use the list button to manage profiles and the gear to open app settings.

## Download

The latest release includes packages for **x86_64 and ARM64** and a `SHA256SUMS` file. [GitHub Releases](https://github.com/michaelbrylevskii/scopefield/releases/latest)

| Package | Installation |
| --- | --- |
| Flatpak | Add [Flathub](https://flathub.org/setup) for the GNOME runtime, then run `flatpak install --user ./Scopefield-<version>-<arch>.flatpak`. |
| DEB | On Ubuntu 24.04 or newer, run `sudo apt install ./scopefield-<version>-<arch>.deb`. Ubuntu calls these architectures `amd64` and `arm64`. |
| RPM | On Fedora 44 or newer, run `sudo dnf install ./scopefield-<version>-1.fc44.<arch>.rpm`. |
| AppImage | Make the file executable and launch it. Use `--appimage-extract-and-run` if FUSE is unavailable. The image uses the host libraries and plugins listed below. It targets glibc 2.39 or newer. |

Scopefield needs read access to the camera and, for the cable shutter button, its Linux input device. The shutter section shows whether the device is accessible.

## Runtime and codecs

Native builds use GTK 4.12+, Libadwaita 1.5+ and GStreamer 1.22+. Install the GStreamer base and good plugin sets for V4L2, JPEG, VP8 and WebM. Install the PulseAudio plugin for audio input, including on PipeWire with `pipewire-pulse`. Scopefield uses `gtk4paintablesink` for preview when available.

The sidebar shows which codecs are available. H.264 needs `h264parse` and either `x264enc` or `openh264enc`. H.265 needs `x265enc` and `h265parse`. AAC needs `avenc_aac` or `voaacenc`. The Flatpak uses plugins from its GNOME runtime.

## Development and license

Build with Rust 1.92+, GTK, Libadwaita and GStreamer development packages, `glib-compile-resources`, libclang, and Linux userspace headers.

```sh
cargo run --locked -- --test-source
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
```

For a local launcher, run `cargo build --release --locked`, then `sh packaging/install.sh "$PWD/target/release/scopefield" "$HOME/.local" "${XDG_DATA_HOME:-$HOME/.local/share}"`.

[Developer documentation in Russian](docs/README.md) · [MIT license](LICENSE) · [Third-party notices](THIRD_PARTY_NOTICES.txt)
