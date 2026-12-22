# Scopefield

[Читать по-русски](README.ru.md)

Scopefield is a GNOME desktop app for USB microscopes and other Video4Linux cameras. It puts the live view and capture controls in one window.

It can switch cameras and capture modes while running, and save full-resolution PNG photos. Press <kbd>Ctrl</kbd>+<kbd>S</kbd> to take a photo. Press <kbd>Ctrl</kbd>+<kbd>R</kbd> to start or stop WebM recording. Photos remain available during recording. By default, captures go into `Scopefield` subfolders under Pictures and Videos.

Switch capture profiles in the header. Open Settings to set the app theme and language, choose capture folders, and select a filename pattern.

For supported USB shutter buttons, bind single, double, and long presses to photo and video actions. The app can learn the button code for a selected camera.

## Run from source

Install Rust 1.92 or newer, the development packages for GTK 4.12+, Libadwaita 1.5+ and GStreamer 1.22+, and libclang plus the Linux userspace headers for the V4L2 bindings. At runtime, GStreamer needs the GTK 4 paintable sink (`gtk4paintablesink`), the Video4Linux, JPEG, VP8 and WebM plugins, and the base plugins.

```sh
cargo run --locked
```

Run with `--test-source` after `--` to use a synthetic camera.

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
