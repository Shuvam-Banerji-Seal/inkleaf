#!/bin/sh
# Lays out the built files under a directory, as they go in a system package.
set -eu
cd "$(dirname "$0")/.."
root=$1
id=io.github.shuvam_banerji_seal.Inkleaf
install -Dm755 -t "$root/usr/bin" target/release/inkleaf
install -Dm644 -t "$root/usr/share/applications" "data/$id.desktop"
install -Dm644 -t "$root/usr/share/icons/hicolor/scalable/apps" "data/$id.svg"
install -Dm644 -t "$root/usr/share/metainfo" "data/$id.metainfo.xml"
