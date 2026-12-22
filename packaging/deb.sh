#!/bin/bash
set -euo pipefail

version=$1
output=$2
arch=$(dpkg --print-architecture)
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT

bash packaging/install.sh "$PWD/target/release/scopefield" "$stage/usr" \
    "$stage/usr/share" "$stage/usr/share/doc/scopefield"
mv "$stage/usr/share/doc/scopefield/LICENSE" "$stage/usr/share/doc/scopefield/copyright"
mkdir -p "$stage/DEBIAN"
cat > "$stage/DEBIAN/control" <<CONTROL
Package: scopefield
Version: $version
Section: video
Priority: optional
Architecture: $arch
Maintainer: Mikhail Brylevskii <41420149+michaelbrylevskii@users.noreply.github.com>
Depends: libc6 (>= 2.39), libgtk-4-1 (>= 4.12), libadwaita-1-0 (>= 1.5), libgdk-pixbuf-2.0-0, libgstreamer1.0-0 (>= 1.22), libgstreamer-plugins-base1.0-0 (>= 1.22), gstreamer1.0-plugins-base, gstreamer1.0-plugins-good, gstreamer1.0-pulseaudio
Suggests: gstreamer1.0-plugins-bad, gstreamer1.0-plugins-ugly, gstreamer1.0-libav
Homepage: https://github.com/michaelbrylevskii/scopefield
Description: GNOME camera for USB microscopes
 Live preview, full-resolution photos, and video capture with camera profiles
 and support for compatible shutter buttons.
CONTROL
mkdir -p "$output"
dpkg-deb --root-owner-group --build "$stage" "$output/scopefield-$version-$arch.deb"
