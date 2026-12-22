# Scopefield

[Читать по-русски](README.ru.md)

Scopefield is a GNOME desktop app for USB microscopes and other Video4Linux cameras. It puts the live view and capture controls in one window.

It can switch cameras and capture modes while running, and save full-resolution PNG or JPEG photos. Press <kbd>Ctrl</kbd>+<kbd>S</kbd> to take a photo or <kbd>Ctrl</kbd>+<kbd>R</kbd> to start or stop recording. Photos remain available during recording. By default, captures go into `Scopefield` subfolders under Pictures and Videos.

Use the Photo and video section in the sidebar to choose the photo format, video container, codecs and audio input. Each profile remembers its settings. Photos default to PNG, and JPEG uses quality 90. Video defaults to WebM with VP8 and no audio.

The profile picker, Settings button, and sidebar toggle are at the top-right of the live view. Settings opens a dialog for the app theme and language, capture folders, and filename patterns.

For supported USB shutter buttons, bind single, double, and long presses to photo and video actions. The app can learn the button code for a selected camera.

## Run from source

Install Rust 1.92 or newer, the development packages for GTK 4.12+, Libadwaita 1.5+ and GStreamer 1.22+, and libclang plus the Linux userspace headers for the V4L2 bindings. At runtime, GStreamer needs the GTK 4 paintable sink (`gtk4paintablesink`), the Video4Linux, JPEG, VP8 and WebM plugins, and the base plugins.

Available formats and codecs depend on the installed GStreamer plugins. For MP4 with H.264 and AAC, install plugins providing `mp4mux`, `x264enc` or `openh264enc` with `h264parse`, and `avenc_aac` or `voaacenc`. Audio input uses the PulseAudio plugin (`pulsesrc`), including on PipeWire with `pipewire-pulse`.

H.265 in Matroska or MP4 requires the GStreamer elements `x265enc` and `h265parse`.

```sh
cargo run --locked
```

Run with `--test-source` after `--` to use a synthetic camera and audio input.

```sh
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
```

## Install the GNOME launcher

Install the binary in a directory on the GNOME session’s `PATH`, then place the desktop entry in the applications directory. This example uses `~/.local/bin`.

```sh
cargo build --release --locked
install -Dm755 target/release/scopefield "$HOME/.local/bin/scopefield"
install -Dm644 data/io.github.michaelbrylevskii.Scopefield.desktop \
  "${XDG_DATA_HOME:-$HOME/.local/share}/applications/io.github.michaelbrylevskii.Scopefield.desktop"
```

Developer documentation is [available in Russian](docs/README.md).
