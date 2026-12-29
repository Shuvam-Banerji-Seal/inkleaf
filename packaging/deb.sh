#!/bin/sh
# Builds a Debian package into dist/. Run it on the oldest release you want to support.
set -eu
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
root=$(mktemp -d); trap 'rm -rf "$root"' EXIT
packaging/stage.sh "$root"
install -Dm644 LICENSE "$root/usr/share/doc/inkleaf/copyright"
mkdir -p "$root/DEBIAN" dist
glibc=$(dpkg-query -W -f='${Version}' libc6 | cut -d- -f1)
cat > "$root/DEBIAN/control" <<C
Package: inkleaf
Version: $version
Architecture: amd64
Maintainer: Shuvam Banerji Seal <118100973+Shuvam-Banerji-Seal@users.noreply.github.com>
Section: graphics
Priority: optional
Depends: libc6 (>= $glibc), libgcc-s1, libgtk-4-1 (>= 4.14), libadwaita-1-0 (>= 1.5)
Homepage: https://github.com/Shuvam-Banerji-Seal/inkleaf
Description: write, sketch and make diagrams on PDFs
 Takes notes in PDFs and in notebooks of its own, with the pressure of a
 drawing tablet or with a mouse. Leaves the original PDF as it was.
C
dpkg-deb --root-owner-group --build "$root" "dist/inkleaf_${version}_amd64.deb"
