//! Saves ink, opens the result again, and looks at the pixels.

use inkleaf_core::{AnnotationLayer, Brush, Color, Content, InkStyle, Stroke};
use inkleaf_pdf::{Error, PageImage, PdfFile};
use kurbo::Point;
use lopdf::{Dictionary, Document, Object, Stream, dictionary};

const RED: Color = Color { r: 220, g: 0, b: 0 };
const YELLOW: Color = Color { r: 255, g: 235, b: 0 };

/// A PDF with one page for each dictionary. Every page has a black bar across
/// y = 300 to 320.
fn pdf(pages: Vec<Dictionary>) -> Vec<u8> {
    let mut doc = Document::with_version("1.5");
    let tree = doc.new_object_id();
    let bar = doc.add_object(Stream::new(dictionary! {}, b"0 g 0 300 600 20 re f".to_vec()));
    let note =
        doc.add_object(dictionary! { "Type" => "Annot", "Subtype" => "Text", "Rect" => vec![0.into(), 0.into(), 9.into(), 9.into()] });
    let list = doc.add_object(vec![Object::Reference(note)]);
    let kids: Vec<Object> = pages
        .into_iter()
        .map(|mut page| {
            page.set("Type", "Page");
            page.set("Parent", tree);
            page.set("Contents", bar);
            match page.get(b"Annots").and_then(Object::as_str) {
                Ok(b"shared") => page.set("Annots", list),
                Ok(b"inline") => page.set("Annots", vec![Object::Reference(note)]),
                _ => {}
            }
            doc.add_object(page).into()
        })
        .collect();
    let count = kids.len() as i64;
    let size = vec![0.into(), 0.into(), 600.into(), 800.into()];
    doc.set_object(tree, dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => count, "MediaBox" => size });
    let root = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => tree });
    doc.trailer.set("Root", root);
    let mut out = Vec::new();
    doc.save_to(&mut out).unwrap();
    out
}

fn ink(brush: Brush, color: Color, width: f64, points: &[(f64, f64, f64)]) -> Content {
    let mut s = Stroke::new(InkStyle::new(brush, color, width));
    for &(x, y, p) in points {
        s.push(Point::new(x, y), p);
    }
    Content::Ink(s)
}

struct Shown {
    file: PdfFile,
    image: PageImage,
    page: usize,
    scale: f64,
}

impl Shown {
    fn new(bytes: Vec<u8>, page: usize, scale: f64) -> Self {
        let file = PdfFile::open(bytes).unwrap();
        let image = file.renderer().render(page, scale).unwrap();
        Self { file, image, page, scale }
    }
    /// The colour at a position in PDF user space.
    fn at(&self, x: f64, y: f64) -> [u8; 3] {
        let p = self.file.pages()[self.page].to_view * Point::new(x, y);
        let (x, y) = ((p.x * self.scale) as usize, (p.y * self.scale) as usize);
        let i = (y * self.image.width as usize + x) * 4;
        self.image.rgba[i..i + 3].try_into().unwrap()
    }
}

fn near(a: [u8; 3], b: [u8; 3]) -> bool {
    a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 3)
}

#[test]
fn ink_lands_where_it_was_drawn_on_turned_and_cropped_pages() {
    let crop = || vec![50.into(), 100.into(), 550.into(), 700.into()];
    let original = pdf(vec![
        dictionary! {},
        dictionary! { "Rotate" => 90 },
        dictionary! { "Rotate" => 180, "CropBox" => crop() },
        dictionary! { "Rotate" => 270, "CropBox" => crop() },
    ]);
    let file = PdfFile::open(original.clone()).unwrap();
    let mut layer = AnnotationLayer::default();
    for page in 0..4 {
        layer.add(page, ink(Brush::Fountain, RED, 8.0, &[(100., 200., 0.5), (200., 200., 0.5)]));
    }
    let saved = file.with_annotations(layer.iter()).unwrap();
    assert!(saved.starts_with(&original), "the original bytes must stay");
    for page in 0..4 {
        let shown = Shown::new(saved.clone(), page, 1.5);
        assert!(near(shown.at(150., 200.), [220, 0, 0]), "page {page}: {:?}", shown.at(150., 200.));
        assert!(near(shown.at(150., 215.), [255; 3]), "page {page}");
        assert!(near(shown.at(150., 310.), [0; 3]), "page {page}: the page itself is still there");
    }
}

#[test]
fn pressure_and_dots_survive() {
    let file = PdfFile::open(pdf(vec![dictionary! {}])).unwrap();
    let mut layer = AnnotationLayer::default();
    layer.add(0, ink(Brush::Fountain, RED, 10.0, &[(100., 500., 0.0), (200., 500., 0.0), (300., 500., 1.0), (400., 500., 1.0)]));
    layer.add(0, ink(Brush::Fountain, RED, 10.0, &[(100., 600., 1.0)]));
    let shown = Shown::new(file.with_annotations(layer.iter()).unwrap(), 0, 2.0);
    // 6 points off the middle: outside the light end, inside the hard one.
    assert!(near(shown.at(150., 506.), [255; 3]));
    assert!(near(shown.at(350., 506.), [220, 0, 0]));
    assert!(near(shown.at(150., 500.), [220, 0, 0]));
    assert!(near(shown.at(100., 606.), [220, 0, 0]), "a dot is a filled circle");
}

#[test]
fn the_marker_keeps_text_black_and_goes_under_ink() {
    let file = PdfFile::open(pdf(vec![dictionary! {}])).unwrap();
    let mut layer = AnnotationLayer::default();
    layer.add(0, ink(Brush::Fountain, RED, 4.0, &[(150., 280., 0.5), (150., 298., 0.5)]));
    layer.add(0, ink(Brush::Marker, YELLOW, 40.0, &[(100., 300., 0.5), (150., 300., 0.5), (200., 300., 0.5)]));
    let shown = Shown::new(file.with_annotations(layer.iter()).unwrap(), 0, 2.0);
    assert!(near(shown.at(120., 310.), [0; 3]), "text: {:?}", shown.at(120., 310.));
    assert!(near(shown.at(120., 290.), [255, 235, 0]), "paper: {:?}", shown.at(120., 290.));
    assert!(near(shown.at(150., 290.), [220, 0, 0]), "ink: {:?}", shown.at(150., 290.));
}

#[test]
fn every_brush_reaches_the_file() {
    let file = PdfFile::open(pdf(vec![dictionary! {}])).unwrap();
    let mut layer = AnnotationLayer::default();
    for (i, brush) in Brush::ALL.into_iter().enumerate() {
        let y = 400. + 40. * i as f64;
        // Three pieces, to catch see-through ink that darkens where they meet.
        layer.add(0, ink(brush, RED, 10.0, &[(100., y, 0.5), (150., y, 0.5), (200., y, 0.5)]));
    }
    let shown = Shown::new(file.with_annotations(layer.iter()).unwrap(), 0, 2.0);
    for (i, brush) in Brush::ALL.into_iter().enumerate() {
        let y = 400. + 40. * i as f64;
        let faded = |c: f64| (255.0 + (c - 255.0) * brush.usual_opacity()).round() as u8;
        let want = [faded(220.), faded(0.), faded(0.)];
        for x in [120., 150., 180.] {
            assert!(near(shown.at(x, y), want), "{brush:?} at {x}: {:?}, not {want:?}", shown.at(x, y));
        }
    }
}

#[test]
fn the_pieces_of_a_stroke_do_not_show() {
    let file = PdfFile::open(pdf(vec![dictionary! {}])).unwrap();
    let brushes = Brush::ALL.into_iter().filter(|b| !b.multiplies());
    for brush in brushes {
        // A slow wave made of many short pieces, with a little pressure noise.
        let at = |i: f64| (100. + i, 500. + 30. * (i / 25.).sin());
        let points: Vec<_> = (0..300).map(|i| (at(i.into()).0, at(i.into()).1, 0.5 + 0.02 * f64::from(i % 3))).collect();
        let mut layer = AnnotationLayer::default();
        layer.add(0, ink(brush, Color { r: 0, g: 0, b: 0 }, 6.0, &points));
        let shown = Shown::new(file.with_annotations(layer.iter()).unwrap(), 0, 3.0);
        // Along the middle, every pixel has the same colour: no gaps, no knots.
        let first = shown.at(at(20.).0, at(20.).1);
        for i in 40..560 {
            let (x, y) = at(f64::from(i) / 2.0);
            assert!(near(shown.at(x, y), first), "{brush:?} at {x}: {:?}, not {first:?}", shown.at(x, y));
        }
    }
}

#[test]
fn annotations_from_other_apps_stay() {
    let original = pdf(vec![
        dictionary! {},
        dictionary! { "Annots" => Object::string_literal("inline") },
        dictionary! { "Annots" => Object::string_literal("shared") },
    ]);
    let file = PdfFile::open(original).unwrap();
    let mut layer = AnnotationLayer::default();
    for page in 0..3 {
        layer.add(page, ink(Brush::Fountain, RED, 2.0, &[(100., 200., 0.5), (200., 200., 0.5)]));
    }
    let doc = Document::load_mem(&file.with_annotations(layer.iter()).unwrap()).unwrap();
    let kinds: Vec<Vec<String>> = doc
        .page_iter()
        .map(|p| {
            doc.get_page_annotations(p)
                .unwrap()
                .iter()
                .map(|a| String::from_utf8_lossy(a.get(b"Subtype").unwrap().as_name().unwrap()).into())
                .collect()
        })
        .collect();
    assert_eq!(kinds, [vec!["Ink"], vec!["Text", "Ink"], vec!["Text", "Ink"]]);
}

#[test]
fn a_saved_file_can_be_annotated_again() {
    let mut bytes = pdf(vec![dictionary! {}]);
    for y in [200., 400.] {
        let mut layer = AnnotationLayer::default();
        layer.add(0, ink(Brush::Fountain, RED, 8.0, &[(100., y, 0.5), (200., y, 0.5)]));
        bytes = PdfFile::open(bytes).unwrap().with_annotations(layer.iter()).unwrap();
    }
    let shown = Shown::new(bytes, 0, 1.0);
    assert!(near(shown.at(150., 200.), [220, 0, 0]) && near(shown.at(150., 400.), [220, 0, 0]));
}

#[test]
fn nothing_drawn_means_nothing_changed() {
    let original = pdf(vec![dictionary! {}]);
    let file = PdfFile::open(original.clone()).unwrap();
    assert_eq!(file.with_annotations([]).unwrap(), original);
}

#[test]
fn files_that_are_not_pdfs_are_refused() {
    assert!(matches!(PdfFile::open(b"hello".to_vec()), Err(Error::Invalid)));
    assert!(matches!(PdfFile::open(Vec::new()), Err(Error::Invalid)));
}

#[test]
fn huge_zoom_stays_within_what_graphics_cards_take() {
    let file = PdfFile::open(pdf(vec![dictionary! {}])).unwrap();
    assert_eq!(file.pages()[0].pixels(1000.0), (6144, 8192));
    assert_eq!(file.pages()[0].pixels(0.0), (1, 1));
}
