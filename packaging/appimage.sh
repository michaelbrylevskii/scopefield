#!/bin/bash
set -euo pipefail

version=$1
output=$2
arch=$(uname -m)
app_id=io.github.michaelbrylevskii.Scopefield
case "$arch" in
    x86_64)
        tool_sha=ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0
        runtime_sha=2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d
        ;;
    aarch64)
        tool_sha=f0837e7448a0c1e4e650a93bb3e85802546e60654ef287576f46c71c126a9158
        runtime_sha=00cbdfcf917cc6c0ff6d3347d59e0ca1f7f45a6df1a428a0d6d8a78664d87444
        ;;
    *) echo "Unsupported AppImage architecture: $arch" >&2; exit 1 ;;
esac

stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
appdir="$stage/Scopefield.AppDir"
bash packaging/install.sh "$PWD/target/release/scopefield" "$appdir/usr"
install -Dm644 packaging/appimage-runtime-notice.txt \
    "$appdir/usr/share/licenses/scopefield/AppImage-runtime.txt"
install -m755 packaging/AppRun "$appdir/AppRun"
ln -s "usr/share/applications/$app_id.desktop" "$appdir/$app_id.desktop"
ln -s "usr/share/icons/hicolor/256x256/apps/$app_id.png" "$appdir/$app_id.png"
ln -s "$app_id.png" "$appdir/.DirIcon"

curl --fail --silent --show-error --location --retry 3 \
    "https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-$arch.AppImage" \
    --output "$stage/appimagetool"
curl --fail --silent --show-error --location --retry 3 \
    "https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-$arch" \
    --output "$stage/runtime"
printf '%s  %s\n' "$tool_sha" "$stage/appimagetool" "$runtime_sha" "$stage/runtime" | sha256sum -c -
chmod +x "$stage/appimagetool"
mkdir -p "$output"
image="$output/Scopefield-$version-$arch.AppImage"
ARCH="$arch" "$stage/appimagetool" --appimage-extract-and-run --runtime-file "$stage/runtime" "$appdir" "$image"
test "$("$image" --appimage-extract-and-run --version)" = "Scopefield $version"
