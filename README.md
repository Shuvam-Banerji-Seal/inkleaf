<div align="center">

<img src="data/io.github.shuvam_banerji_seal.Inkleaf.svg" width="112" alt="">

# Inkleaf

Write, sketch and make diagrams on PDFs, with the pressure of your pen

[![Build](https://github.com/Shuvam-Banerji-Seal/inkleaf/actions/workflows/build.yml/badge.svg)](https://github.com/Shuvam-Banerji-Seal/inkleaf/actions/workflows/build.yml)
[![Release](https://img.shields.io/github/v/release/Shuvam-Banerji-Seal/inkleaf)](https://github.com/Shuvam-Banerji-Seal/inkleaf/releases/latest)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue)](LICENSE)

[Install](#install) | [Keys](#keys) | [How it works](docs/architecture.md) | [Roadmap](docs/roadmap.md) | [Changelog](CHANGELOG.md)

<img src="docs/screenshots/sketch.png" width="860" alt="Sketches and notes on dotted paper, with the tools above the page and the pen's settings beside it">

</div>

Inkleaf is a Linux app for taking notes in PDFs and in notebooks of your own. It is made with Rust, GTK 4 and libadwaita. The original PDF stays as it was, your ink stays editable, and other PDF apps show it too.

It is an early version. Search is still missing, for example, and the [roadmap](docs/roadmap.md) shows what comes next.

## Features

<table>
<tr>
<td width="50%"><img src="docs/screenshots/diagram.png" alt="A flowchart, with arrows around the selected box"></td>
<td>

### Diagrams that stay connected

Draw a box and type. The arrows around it add the next one, of any kind, already connected. Or drag them to a box that is there. Lines follow when you move things, and their ends can move to other boxes. There are 13 kinds of boxes, and templates for flowcharts, mind maps, org charts and timelines.

</td>
</tr>
<tr>
<td>

### Paper your way

Ruled, squared, dotted, graph, isometric, Cornell or music. Choose the line spacing, the margin, the page size, and any colour for the lines and the page. Notebooks always have one empty page ahead.

</td>
<td width="50%"><img src="docs/screenshots/paper.png" alt="Setting up ruled paper, with a preview of the page"></td>
</tr>
<tr>
<td width="50%"><img src="docs/screenshots/dark.png" alt="A PDF on dark squared paper, with light text and orange notes"></td>
<td>

### Any page, at any time

Change the paper under one page or all of them, in any PDF. On dark paper, black text turns light. You can always go back to the original.

</td>
</tr>
</table>

**Writing and drawing**
- **Nine pens:** ballpoint, technical pen, felt-tip, fountain pen, brush, calligraphy, pencil, soft pencil and watercolour. Most follow the pressure of your tablet, each in its own way.
- **Marker:** keeps the text under it readable.
- **Two erasers:** one removes whole strokes, the other only what you touch.
- **Lasso:** circle things to move, resize, recolour, copy or delete them.

**Writing neatly**
- **Steady hand:** takes the shaking out of your lines, without rounding off corners or trailing behind the pen. Press `Y` to turn it on or off, and set its strength in the pen panel.

**Sketching**
- **Tidy shapes:** draw a line, box or circle, hold still, and it becomes a clean one.
- **Symmetry and a grid** to hold on to.

**Made to be quick**
- Everything about the ink is right above the page. Right-click to open the same controls under the pen.
- Save your own pens, and change the colours of the palette or pick a ready-made one.
- Inkleaf remembers your pens, your files and the page you were on.

## Install

Download a file from the [latest release](https://github.com/Shuvam-Banerji-Seal/inkleaf/releases/latest).

**Ubuntu 24.04 or newer, Debian 13 or newer**

```sh
sudo apt install ./inkleaf_*_amd64.deb
```

**Arch Linux**

```sh
sudo pacman -U inkleaf-*-x86_64.pkg.tar.zst
```

**Other distributions** with GTK 4.14 and libadwaita 1.5 or newer

```sh
tar xf inkleaf-*-linux-x86_64.tar.gz
cd inkleaf-*/
./install.sh
```

This puts Inkleaf in `~/.local`, for your account only. `./install.sh --uninstall` removes it again.

**From source**, with Rust 1.92 or newer

```sh
sudo pacman -S gtk4 libadwaita glib2-devel                            # Arch
sudo apt install libgtk-4-dev libadwaita-1-dev libglib2.0-dev-bin     # Debian, Ubuntu

git clone https://github.com/Shuvam-Banerji-Seal/inkleaf
cd inkleaf
cargo build --release && ./install.sh
```

## Keys

| Key | Does | Key | Does |
|---|---|---|---|
| `P` or `B` | Pen | `Ctrl+Z`, `Ctrl+Shift+Z` | Undo, redo |
| `M` | Marker | `Ctrl+C`, `Ctrl+X`, `Ctrl+V` | Copy, cut, paste |
| `E` | Eraser, and again for the other one | `Ctrl+D`, `Del` | Duplicate, delete |
| `Y` | Steady hand | `Enter` or `F2` | Type in the selected box |
| `S` | Lasso | `Ctrl+A`, `Esc` | Select the page, select nothing |
| `L`, `W`, `R`, `I` | Line, arrow, rectangle, ellipse | `Ctrl+N`, `Ctrl+Shift+N` | New notebook, one more page |
| `D`, `C`, `T` | Diagram, connector, text | | |
| `N`, or hold `Space` | Pan | `Ctrl+S`, `Ctrl+Shift+S` | Save, save as |
| Right click | Quick palette | `Ctrl++`, `Ctrl+-`, `Ctrl+0` | Zoom in, out, 100 % |
| `F8`, `F9` | Pen panel, page sidebar | `Ctrl+5`, `Ctrl+6`, `F11` | Fit page, fit width, full screen |

Turning a pen around to its eraser end erases, whatever the tool.

If lines come out too thin or too wide, change **Pressure** in the pen panel.

## With a T5050 tablet

The keys above include what the buttons and dial of [t5050-tablet](https://github.com/Shuvam-Banerji-Seal/t5050-tablet) send to begin with. One thing needs setting up: that driver makes the pen scroll in apps it doesn't know. To draw instead, open **T5050 Tablet**, go to **Pen**, and under **Drawing apps** add:

```
io.github.shuvam_banerji_seal.Inkleaf
```

To open the quick palette from the pen, set one of its buttons to right click.

## Your files

- The first time you save a PDF, Inkleaf asks for a new name, so the original stays as it was.
- Saving adds to the end of the PDF and leaves the rest as it is. Saving again replaces only that part.
- Everything stays on your computer. Inkleaf never connects to the internet.

## Limits

- Developed on Arch Linux. Few pens and tablets have been tried so far, so reports about yours are welcome.
- Dark paper turns the pictures in a PDF into negatives as well.
- If the app crashes, what you didn't save is lost.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) for how to build, test and change Inkleaf. Report security problems [privately](SECURITY.md). Inkleaf is [MIT licensed](LICENSE).
