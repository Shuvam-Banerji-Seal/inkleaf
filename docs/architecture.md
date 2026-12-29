# How Inkleaf works

```
inkleaf  ──────►  inkleaf-pdf  ──────►  inkleaf-core
the app           hayro draws,          pens, shapes,
(GTK 4)           lopdf writes          erasing, undo
```

Each crate only knows the ones to its right. The core has no files and no display, so it can be tested completely, and the PDF libraries never show up outside `inkleaf-pdf`.

## The original never changes

An open PDF is read once and stays as it is. Adding a page makes a new `PdfFile`, with the original bytes at its start. What you draw goes into an `AnnotationLayer` next to it. Saving takes the original bytes and appends the annotations, which the PDF format calls an incremental update. So:

- saving twice doesn't add anything twice, and undo still works after saving
- nothing that Inkleaf doesn't understand gets lost
- signatures in the original still cover the bytes they signed

Before a file is written, the result is opened again to check that it has the same pages. Then it replaces the old file in one step.

## Editing saved ink

Every stroke is a normal PDF ink annotation with a drawing that all viewers show. Beside that it has a private `/Inkleaf` entry with the pen, the pressure and the opacity, and the end of the file has the length of the original in `/InkleafBase`.

When a file is opened, `inkleaf-pdf/src/load.rs` reads the strokes back and cuts the file off at that length. So saving a hundred times doesn't make it any longer. If another app has written to the file since, the annotations are taken off their pages instead, and everything else stays. Strokes that another app has changed are left alone.

Notebooks also have `/InkleafPaper`, so that new pages match the others.

## Coordinates

Strokes are in PDF user space: points, with y pointing up. `PageInfo::to_view` turns that into the page as you see it, including rotation and cropping. The canvas adds zoom and scrolling. The way back, from the pen to the file, is the inverse of the same transform.

## From pen to file

1. `canvas/input.rs` gets the pen from GTK, with pressure, and adds points to a `Stroke`.
2. While the pen is down, only that stroke is drawn anew. Finished ink is kept as images, one for the marker and one for the rest, so a full page is as quick as an empty one.
3. `Stroke::paint` turns the points into one path. `canvas/ink.rs` draws it on the screen, and `inkleaf-pdf/src/save.rs` writes the same one to the file.

Everything on a page is a `Content`: ink, a node, a connector or a sheet of paper. `Content::paints` turns each into simple steps, and both the screen and the file are drawn from those.

- **Connectors** keep the ids of their nodes. After any change, `AnnotationLayer::settle` moves their ends to where the nodes are, in the same step for undo.
- **Text** becomes outlines in `text.rs`, so other apps need no fonts. The words are saved as well, as the note of the annotation.
- **Paper** goes below everything else and blends with the page: light paper multiplies with it, and for dark paper the page is turned into its negative first. Pages without a background are transparent in a PDF, so `Sheet::paints` gives them one before that.

What makes a pen a pen is in `Brush`, in the core: how its width follows pressure and direction, how see-through it is, and whether it multiplies with the page. Shapes are strokes as well, so erasing, saving and undo work for them without extra code.

Pages are drawn on a thread of their own, in `worker.rs`. It gets one job at a time, chosen when the last one is done, so scrolling quickly past pages doesn't leave a queue behind.

## Why these libraries

| Choice | Reason |
|---|---|
| **GTK 4** | Passes on pen pressure and the eraser end on Wayland. egui and other toolkits built on winit 0.30 don't support tablets on Linux. |
| **hayro** | Draws PDFs in pure Rust, so there is no C++ library to ship. |
| **lopdf** | Can append to a PDF without rewriting it. |

## Adding a kind of annotation

Add it to `Content` in `inkleaf-core/src/layer.rs`. The compiler then lists the places that need to handle it: its size, erasing it, drawing it, and saving it.
