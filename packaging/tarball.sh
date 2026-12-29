#!/bin/sh
# Packs the built app with the installer, into dist/.
set -eu
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
name=inkleaf-$version-linux-x86_64
rm -rf "dist/$name"
install -Dm755 -t "dist/$name/bin" target/release/inkleaf
cp -r data install.sh README.md LICENSE "dist/$name/"
tar -C dist --owner=0 --group=0 -czf "dist/$name.tar.gz" "$name"
rm -rf "dist/$name"
echo "dist/$name.tar.gz"
