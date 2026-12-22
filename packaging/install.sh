#!/bin/sh
set -eu

binary=$1
prefix=$2
data_dir=${3:-"$prefix/share"}
app_id=io.github.michaelbrylevskii.Scopefield
cd "$(dirname "$0")/.."

install -Dm755 "$binary" "$prefix/bin/scopefield"
install -Dm644 "data/$app_id.desktop" "$data_dir/applications/$app_id.desktop"
install -Dm644 "data/$app_id.metainfo.xml" "$data_dir/metainfo/$app_id.metainfo.xml"
install -Dm644 "data/icons/$app_id.png" "$data_dir/icons/hicolor/256x256/apps/$app_id.png"
install -Dm644 "data/icons/$app_id-48.png" "$data_dir/icons/hicolor/48x48/apps/$app_id.png"
