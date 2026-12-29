# Contributing

Bug reports and changes are welcome. Reports about pens and tablets are especially useful, because there are many kinds and few have been tried.

## Build

You need Rust 1.92 or newer, plus the GTK 4 and libadwaita development files (`gtk4 libadwaita glib2-devel` on Arch, `libgtk-4-dev libadwaita-1-dev libglib2.0-dev-bin` on Debian and Ubuntu).

```sh
cargo run -- paper.pdf
cargo build --release && ./install.sh
```

## Layout

| Folder | What's in it |
|---|---|
| [`crates/inkleaf-core`](crates/inkleaf-core) | Pens, pressure, shapes, diagrams, paper and undo. It uses no files and no display, so all of it can be tested. |
| [`crates/inkleaf-pdf`](crates/inkleaf-pdf) | Draws pages, writes annotations into PDF files, and reads them back |
| [`crates/inkleaf`](crates/inkleaf) | The app |
| [`data`](data) | Icon, menu entry and software centre listing |
| [`docs`](docs) | [How it works](docs/architecture.md), the [roadmap](docs/roadmap.md) and screenshots |
| [`packaging`](packaging) | Arch, Debian and tarball packages |
| [`scripts`](scripts) | Tests that need a display, and the script that takes the screenshots |

## Test

```sh
cargo test
cargo clippy --all-targets
cargo build && scripts/ui-test.py        # uses the app on invisible displays
```

`ui-test.py` needs Xvfb, libXtst and ImageMagick. It clicks at fixed places, which were measured on Arch Linux, so it can fail with other fonts or versions of libadwaita. If you change how the app looks, run `scripts/screenshots.py` to update the pictures.

If you change what gets saved, open a saved file in another PDF app too. The tests compare with poppler if `pdftoppm` is installed.

## Release

1. Change the version in `Cargo.toml` and `packaging/PKGBUILD`, and add it to `CHANGELOG.md` and the `metainfo.xml` file in `data`.
2. Push a tag such as `v0.2.0`. GitHub builds the Debian package and the tarball and adds them to the release.
3. Build the Arch package with `makepkg` from `packaging/PKGBUILD`, and add it to the release.
