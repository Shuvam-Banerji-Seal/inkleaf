//! Ink stays editable after saving, whatever happens to the file in between.

use inkleaf_core::{
    A4, AnnotationLayer, Blend, Brush, Color, Content, Fill, InkStyle, Paper, Pattern, Route, Sheet, Stroke, Template, Tips, template,
};
use inkleaf_pdf::PdfFile;
use kurbo::Point;
use lopdf::{Document, IncrementalDocument, Object, dictionary};

fn strokes() -> Vec<(usize, Content)> {
    let color = Color { r: 211, g: 34, b: 42 };
    let draw = |(i, brush): (usize, Brush)| {
        let mut s = Stroke::new(InkStyle { opacity: 0.8, ..InkStyle::new(brush, color, 1.0 + i as f64 / 3.0) });
        for x in 0..40 {
            let x = f64::from(x);
            s.push(Point::new(60.0 + x * 3.0, 100.0 + 30.0 * i as f64 + (x / 4.0).sin() * 9.0), x / 40.0);
        }
        (i % 2, Content::Ink(s))
    };
    Brush::ALL.into_iter().enumerate().map(draw).collect()
}

/// A book with two pages, and the same with ink.
fn book() -> (PdfFile, Vec<u8>) {
    let file = PdfFile::notebook(Paper::new(Pattern::Ruled), A4, 1).unwrap().with_page(Paper::new(Pattern::Dotted), A4).unwrap();
    let saved = file.with_annotations(AnnotationLayer::with(strokes()).iter()).unwrap();
    (file, saved)
}

fn same(a: &[(usize, Content)], b: &[(usize, Content)]) {
    let sorted = |list: &[(usize, Content)]| {
        let ink =
            |(page, c): &(usize, Content)| if let Content::Ink(s) = c { (*page, s.style.brush.id(), s.clone()) } else { panic!("{c:?}") };
        let mut list: Vec<_> = list.iter().map(ink).collect();
        list.sort_by_key(|(page, id, _)| (*page, *id));
        list
    };
    let (a, b) = (sorted(a), sorted(b));
    assert_eq!(a.len(), b.len());
    for ((pa, _, a), (pb, _, b)) in a.iter().zip(&b) {
        assert_eq!((pa, a.style.brush, a.style.color, a.points().len()), (pb, b.style.brush, b.style.color, b.points().len()));
        assert!((a.style.width - b.style.width).abs() < 0.01 && (a.style.opacity - b.style.opacity).abs() < 0.01);
        assert!(a.points().iter().zip(b.points()).all(|(p, q)| p.pos.distance(q.pos) < 0.01 && (p.pressure - q.pressure).abs() < 0.01));
    }
}

fn pixels(file: &PdfFile, page: usize) -> Vec<u8> {
    file.renderer().render(page, 1.0).unwrap().rgba
}

#[test]
fn ink_comes_back_and_the_page_is_clean() {
    let (original, saved) = book();
    let (file, ink) = PdfFile::open_to_edit(saved.clone()).unwrap();
    same(&ink, &strokes());
    for page in 0..2 {
        assert!(pixels(&file, page) == pixels(&original, page), "page {page} still has ink");
        assert!(pixels(&PdfFile::open(saved.clone()).unwrap(), page) != pixels(&original, page), "other apps show it");
    }
}

#[test]
fn saving_again_and_again_does_not_grow_the_file() {
    let (_, first) = book();
    let mut data = first.clone();
    for _ in 0..5 {
        let (file, ink) = PdfFile::open_to_edit(data).unwrap();
        data = file.with_annotations(AnnotationLayer::with(ink).iter()).unwrap();
    }
    assert!(data.len().abs_diff(first.len()) < 200, "{} became {}", first.len(), data.len());
    // And erasing everything gives back the file without ink, to the byte.
    let (original, _) = book();
    let (file, _) = PdfFile::open_to_edit(data).unwrap();
    assert!(file.with_annotations([]).unwrap() == original.with_annotations([]).unwrap());
}

#[test]
fn pages_can_be_added_after_reopening() {
    let (_, saved) = book();
    let (file, ink) = PdfFile::open_to_edit(saved).unwrap();
    let longer = file.with_page(Paper::new(Pattern::Plain), A4).unwrap();
    let saved = longer.with_annotations(AnnotationLayer::with(ink).iter()).unwrap();
    let (file, ink) = PdfFile::open_to_edit(saved).unwrap();
    assert_eq!(file.pages().len(), 3);
    same(&ink, &strokes());
}

/// What another app does that adds a note to the first page.
fn with_note(data: Vec<u8>) -> Vec<u8> {
    let doc = Document::load_mem(&data).unwrap();
    let page = doc.page_iter().next().unwrap();
    let mut doc = IncrementalDocument::create_from(data, doc);
    let note = doc
        .new_document
        .add_object(dictionary! { "Type" => "Annot", "Subtype" => "Text", "Rect" => vec![0.into(), 0.into(), 9.into(), 9.into()] });
    doc.opt_clone_object_to_new_document(page).unwrap();
    let page = doc.new_document.get_dictionary_mut(page).unwrap();
    page.get_mut(b"Annots").unwrap().as_array_mut().unwrap().push(note.into());
    let mut out = Vec::new();
    doc.save_to(&mut out).unwrap();
    out
}

fn kinds(data: &[u8]) -> Vec<String> {
    let doc = Document::load_mem(data).unwrap();
    let page = doc.page_iter().next().unwrap();
    doc.get_page_annotations(page)
        .unwrap()
        .iter()
        .map(|a| String::from_utf8_lossy(a.get(b"Subtype").unwrap().as_name().unwrap()).into())
        .collect()
}

#[test]
fn what_another_app_added_later_stays() {
    let (_, saved) = book();
    let (file, ink) = PdfFile::open_to_edit(with_note(saved)).unwrap();
    same(&ink, &strokes());
    let again = file.with_annotations([]).unwrap();
    assert_eq!(kinds(&again), ["Text"], "the note is there and the ink is gone");
}

#[test]
fn a_file_that_was_written_anew_works_too() {
    let (_, saved) = book();
    let mut doc = Document::load_mem(&saved).unwrap();
    doc.trailer.remove(b"InkleafBase");
    doc.renumber_objects();
    let mut anew = Vec::new();
    doc.save_to(&mut anew).unwrap();
    let (original, _) = book();
    let (file, ink) = PdfFile::open_to_edit(anew).unwrap();
    same(&ink, &strokes());
    assert!(pixels(&file, 0) == pixels(&original, 0));
}

#[test]
fn ink_that_another_app_moved_is_left_alone() {
    let (_, saved) = book();
    let doc = Document::load_mem(&saved).unwrap();
    let page = doc.page_iter().next().unwrap();
    let moved = doc.get_dictionary(page).unwrap().get(b"Annots").unwrap().as_array().unwrap()[0].as_reference().unwrap();
    let mut doc = IncrementalDocument::create_from(saved, doc);
    doc.opt_clone_object_to_new_document(moved).unwrap();
    let rect: Vec<Object> = vec![300.into(), 300.into(), 420.into(), 330.into()];
    doc.new_document.get_dictionary_mut(moved).unwrap().set("Rect", rect);
    let mut data = Vec::new();
    doc.save_to(&mut data).unwrap();
    let (file, ink) = PdfFile::open_to_edit(data).unwrap();
    assert_eq!(ink.len(), strokes().len() - 1);
    assert_eq!(kinds(&file.with_annotations([]).unwrap()), ["Ink"], "the moved one is part of the page now");
}

#[test]
fn diagrams_come_back_with_their_connections() {
    let blue = Color { r: 31, g: 85, b: 214 };
    let (mut nodes, mut lines) = template(Template::Flowchart, Point::new(300., 420.), 0.0, 1, blue, 11.0);
    nodes[1].label.as_mut().unwrap().text = "Straße, नमस्ते (a \\ b)\nsecond line".into();
    nodes[2].fill = Fill::Solid;
    lines[0].dashed = true;
    lines[1].tips = Tips::Both;
    lines[2].route = Route::Curved;
    let all: Vec<_> = nodes.into_iter().map(Content::Node).chain(lines.into_iter().map(Content::Connector)).map(|c| (0, c)).collect();
    let file = PdfFile::notebook(Paper::new(Pattern::Plain), A4, 1).unwrap();
    let saved = file.with_annotations(AnnotationLayer::with(all.clone()).iter()).unwrap();
    let shown = pixels(&PdfFile::open(saved.clone()).unwrap(), 0);
    assert!(shown.chunks(4).filter(|p| p[..3] != [255; 3]).count() > 5000, "other apps show it");
    let (clean, back) = PdfFile::open_to_edit(saved).unwrap();
    assert!(pixels(&clean, 0) == pixels(&file, 0));
    assert_eq!(back.len(), all.len());
    for ((_, before), (_, after)) in all.iter().zip(&back) {
        match (before, after) {
            (Content::Node(a), Content::Node(b)) => {
                assert_eq!((a.id, a.shape, a.fill, a.color, &a.label), (b.id, b.shape, b.fill, b.color, &b.label));
                assert!(a.center.distance(b.center) < 1e-3 && (a.size.width - b.size.width).abs() < 1e-3);
            }
            (Content::Connector(a), Content::Connector(b)) => {
                assert_eq!(
                    (a.from.node, a.to.node, a.route, a.tips, a.dashed, &a.label),
                    (b.from.node, b.to.node, b.route, b.tips, b.dashed, &b.label)
                );
                assert!(a.from.at.distance(b.from.at) < 1e-3);
            }
            other => panic!("{other:?}"),
        }
    }
}

#[test]
fn paper_can_change_under_anything() {
    // A page with a white background and a black bar of its own.
    let mut doc = Document::with_version("1.5");
    let tree = doc.new_object_id();
    let bar = doc.add_object(lopdf::Stream::new(dictionary! {}, b"1 g 0 0 300 400 re f 0 g 0 100 300 50 re f".to_vec()));
    let size = vec![0.into(), 0.into(), 300.into(), 400.into()];
    let pages: Vec<Object> = (0..60)
        .map(|_| doc.add_object(dictionary! { "Type" => "Page", "Parent" => tree, "Contents" => bar, "MediaBox" => size.clone() }).into())
        .collect();
    doc.set_object(tree, dictionary! { "Type" => "Pages", "Kids" => pages, "Count" => 60 });
    let root = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => tree });
    doc.trailer.set("Root", root);
    let mut original = Vec::new();
    doc.save_to(&mut original).unwrap();
    let file = PdfFile::open(original.clone()).unwrap();

    let at = |rgba: &[u8], x: usize, y: usize| -> [u8; 3] { rgba[(y * 300 + x) * 4..][..3].try_into().unwrap() };
    let near = |a: [u8; 3], b: [u8; 3]| a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 3);
    let (cream, board) = (Color { r: 251, g: 245, b: 228 }, Color { r: 43, g: 47, b: 54 });
    for (sheet, text) in [(cream, [0, 0, 0]), (board, [255, 255, 255])] {
        let paper = Paper { sheet, ..Paper::new(Pattern::Plain) };
        let put = Sheet { paper, size: kurbo::Size::new(300., 400.), place: kurbo::Affine::IDENTITY, covers: false };
        let mut layer = AnnotationLayer::default();
        layer.set_sheets((0..60).map(|p| (p, Some(put.clone()))).collect());
        let saved = file.with_annotations(layer.iter()).unwrap();
        let shown = pixels(&PdfFile::open(saved.clone()).unwrap(), 59);
        assert!(near(at(&shown, 20, 20), [sheet.r, sheet.g, sheet.b]), "the page is {:?}", at(&shown, 20, 20));
        assert!(near(at(&shown, 20, 275), text), "its text is {:?}", at(&shown, 20, 275));
        assert_eq!(PdfFile::open_to_edit(saved).unwrap().1, (0..60).map(|p| (p, Content::Sheet(put.clone()))).collect::<Vec<_>>());
    }
    // Sixty times the same graph paper is stored once.
    let graph =
        Sheet { paper: Paper::new(Pattern::Millimetre), size: kurbo::Size::new(300., 400.), place: kurbo::Affine::IDENTITY, covers: false };
    let mut layer = AnnotationLayer::default();
    layer.set_sheets((0..60).map(|p| (p, Some(graph.clone()))).collect());
    let many = file.with_annotations(layer.iter()).unwrap().len() - original.len();
    assert!(many < 80_000, "{many} bytes");
}

/// Pages without a background are transparent there, which some blend modes
/// depend on. This crate's own renderer starts out white and can't tell, so
/// ask another program, if it is there.
#[test]
fn dark_paper_works_in_other_apps() {
    let dark = Color { r: 43, g: 47, b: 54 };
    let mut doc = Document::with_version("1.5");
    let tree = doc.new_object_id();
    let bar = doc.add_object(lopdf::Stream::new(dictionary! {}, b"0 g 0 100 300 50 re f".to_vec()));
    let size = vec![0.into(), 0.into(), 300.into(), 400.into()];
    let page = doc.add_object(dictionary! { "Type" => "Page", "Parent" => tree, "Contents" => bar, "MediaBox" => size });
    doc.set_object(tree, dictionary! { "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1 });
    let root = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => tree });
    doc.trailer.set("Root", root);
    let mut original = Vec::new();
    doc.save_to(&mut original).unwrap();
    let paper = Paper { sheet: dark, ..Paper::new(Pattern::Plain) };
    let sheet = Sheet { paper, size: kurbo::Size::new(300., 400.), place: kurbo::Affine::IDENTITY, covers: false };
    let blends: Vec<_> = sheet.paints().iter().map(|p| p.blend).collect();
    assert_eq!(blends, [Blend::Multiply, Blend::Difference, Blend::Screen]);
    let mut layer = AnnotationLayer::default();
    layer.set_sheets(vec![(0, Some(sheet))]);
    let saved = PdfFile::open(original).unwrap().with_annotations(layer.iter()).unwrap();

    let path = std::env::temp_dir().join(format!("inkleaf-dark-{}.pdf", std::process::id()));
    std::fs::write(&path, saved).unwrap();
    let shown = std::process::Command::new("pdftoppm").args(["-r", "72"]).arg(&path).output();
    std::fs::remove_file(&path).unwrap();
    let Ok(shown) = shown else { return eprintln!("pdftoppm is not installed") };
    // The pixels are at the end, after a short header.
    let rgb = &shown.stdout[shown.stdout.len() - 300 * 400 * 3..];
    let at = |x: usize, y: usize| &rgb[(y * 300 + x) * 3..][..3];
    let near = |a: &[u8], b: [u8; 3]| a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 3);
    assert!(near(at(20, 20), [43, 47, 54]), "the page is {:?}", at(20, 20));
    assert!(near(at(20, 275), [255; 3]), "its text is {:?}", at(20, 275));
}
