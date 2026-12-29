use inkleaf_core::{A4, AnnotationLayer, Brush, Color, Content, InkStyle, Paper, Pattern, Stroke};
use inkleaf_pdf::PdfFile;
use kurbo::{Point, Size};
use lopdf::{Document, Object, dictionary};

/// How much of a page is not white, from 0 to 1.
fn printed(file: &PdfFile, page: usize) -> f64 {
    let image = file.renderer().render(page, 1.0).unwrap();
    let marked = image.rgba.chunks(4).filter(|p| p[..3] != [255; 3]).count();
    marked as f64 / f64::from(image.width * image.height)
}

#[test]
fn every_paper_can_start_a_notebook() {
    for paper in Pattern::ALL.map(Paper::new) {
        for size in [A4, Size::new(A4.height, A4.width)] {
            let file = PdfFile::notebook(paper, size, 1).unwrap();
            let page = file.pages()[0].size;
            assert!((page.width - size.width).abs() < 0.1 && (page.height - size.height).abs() < 0.1);
            let share = printed(&file, 0);
            assert!(if paper.pattern == Pattern::Plain { share == 0.0 } else { share > 0.01 }, "{paper:?}: {share}");
        }
    }
}

#[test]
fn pages_can_be_added_again_and_again() {
    let mut file = PdfFile::notebook(Paper::new(Pattern::Plain), A4, 1).unwrap();
    for (i, paper) in Pattern::ALL.map(Paper::new).into_iter().enumerate() {
        file = file.with_page(paper, A4).unwrap();
        assert_eq!(file.pages().len(), i + 2);
        assert_eq!(printed(&file, i + 1) > 0.0, paper.pattern != Pattern::Plain);
    }
}

#[test]
fn a_new_page_inherits_nothing_and_takes_ink() {
    // Turned pages in a tree with two levels, and the list of pages apart.
    let mut doc = Document::with_version("1.5");
    let (root, branch) = (doc.new_object_id(), doc.new_object_id());
    let leaf = doc.add_object(dictionary! { "Type" => "Page", "Parent" => branch });
    doc.set_object(branch, dictionary! { "Type" => "Pages", "Parent" => root, "Kids" => vec![leaf.into()], "Count" => 1 });
    let kids = doc.add_object(vec![Object::Reference(branch)]);
    let size = vec![0.into(), 0.into(), 300.into(), 500.into()];
    doc.set_object(root, dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => 1, "MediaBox" => size, "Rotate" => 90 });
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => root });
    doc.trailer.set("Root", catalog);
    let mut original = Vec::new();
    doc.save_to(&mut original).unwrap();

    let file = PdfFile::open(original.clone()).unwrap();
    assert_eq!(file.pages()[0].size, Size::new(500.0, 300.0));
    let longer = file.with_page(Paper::new(Pattern::Plain), Size::new(200.0, 400.0)).unwrap();
    assert_eq!(longer.pages()[1].size, Size::new(200.0, 400.0));

    let mut layer = AnnotationLayer::default();
    let mut stroke = Stroke::new(InkStyle::new(Brush::Ballpoint, Color { r: 0, g: 0, b: 0 }, 20.0));
    stroke.push(Point::new(50.0, 200.0), 0.5);
    stroke.push(Point::new(150.0, 200.0), 0.5);
    layer.add(1, Content::Ink(stroke));
    let saved = longer.with_annotations(layer.iter()).unwrap();
    assert!(saved.starts_with(&original));
    let saved = PdfFile::open(saved).unwrap();
    assert_eq!(printed(&saved, 0), 0.0, "the ink is not on the first page");
    assert!((printed(&saved, 1) - 100.0 * 20.0 / 80_000.0).abs() < 0.01);
}

#[test]
fn a_notebook_remembers_its_paper() {
    let cream = Color { r: 250, g: 243, b: 224 };
    let paper = Paper { spacing: 6.5, margin: true, sheet: cream, ..Paper::new(Pattern::Dotted) };
    let file = PdfFile::notebook(paper, A4, 40).unwrap();
    let image = file.renderer().render(39, 1.0).unwrap();
    assert_eq!(image.rgba[..3], [250, 243, 224], "the sheet has its colour");
    let longer = file.with_page(Paper::new(Pattern::Plain), A4).unwrap();
    let (notebook, pages) = longer.papers();
    assert_eq!((notebook, pages.len(), pages[0], pages[40]), (Some(paper), 41, Some(paper), Some(Paper::new(Pattern::Plain))));
}
