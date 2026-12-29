//! Pages to write on: new notebooks, and more pages for any PDF.

use crate::{Error, save::BASE};
use inkleaf_core::{Color, Paper, Pattern};
use kurbo::Size;
use lopdf::{Dictionary, Document, IncrementalDocument, Object, ObjectId, Stream, dictionary};
use std::fmt::Write;

pub fn notebook(paper: Paper, size: Size, pages: usize) -> Result<Vec<u8>, Error> {
    let mut doc = Document::with_version("1.7");
    let tree = doc.new_object_id();
    let print = add_print(&mut doc, paper, size)?;
    let kids: Vec<Object> = (0..pages).map(|_| add_page(&mut doc, tree, print, paper, size).into()).collect();
    doc.set_object(tree, dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => pages as i64 });
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => tree, "InkleafPaper" => describe(paper) });
    doc.trailer.set("Root", catalog);
    let mut out = Vec::new();
    doc.save_to(&mut out).map_err(lopdf::Error::from)?;
    Ok(out)
}

/// Adds a page at the end, as an incremental update.
pub fn append(original: &[u8], paper: Paper, size: Size) -> Result<Vec<u8>, Error> {
    let previous = Document::load_mem(original)?;
    let tree = previous.catalog()?.get(b"Pages")?.as_reference()?;
    let mut doc = IncrementalDocument::create_from(original.to_vec(), previous);
    doc.new_document.trailer.remove(BASE.as_bytes());
    let print = add_print(&mut doc.new_document, paper, size)?;
    let page = add_page(&mut doc.new_document, tree, print, paper, size);

    doc.opt_clone_object_to_new_document(tree)?;
    let root = doc.new_document.get_dictionary_mut(tree)?;
    let count = root.get(b"Count")?.as_i64()?;
    root.set("Count", count + 1);
    // The list of pages may be an object of its own.
    if let Ok(kids) = root.get(b"Kids")?.as_reference() {
        doc.opt_clone_object_to_new_document(kids)?;
        doc.new_document.get_object_mut(kids)?.as_array_mut()?.push(page.into());
    } else {
        root.get_mut(b"Kids")?.as_array_mut()?.push(page.into());
    }
    let mut out = Vec::new();
    doc.save_to(&mut out).map_err(lopdf::Error::from)?;
    Ok(out)
}

/// Kept in notebooks, so that pages added later look the same.
pub fn describe(paper: Paper) -> Dictionary {
    let color = |c: Color| vec![i64::from(c.r).into(), i64::from(c.g).into(), i64::from(c.b).into()];
    dictionary! {
        "Pattern" => Object::string_literal(paper.pattern.id()),
        "Spacing" => Object::Real(paper.spacing),
        "Margin" => paper.margin,
        "Lines" => color(paper.lines),
        "Sheet" => color(paper.sheet),
    }
}

/// The paper of a notebook, and that of each page. Nothing for pages that are
/// not from Inkleaf.
pub fn of(data: &[u8]) -> (Option<Paper>, Vec<Option<Paper>>) {
    if !crate::load::contains(data, b"/InkleafPaper") {
        return (None, vec![]);
    }
    let Ok(doc) = Document::load_mem(data) else { return (None, vec![]) };
    let paper = |d: &Dictionary| d.get(b"InkleafPaper").and_then(Object::as_dict).ok().and_then(read);
    let notebook = doc.catalog().ok().and_then(paper);
    let pages = doc.page_iter().map(|p| doc.get_dictionary(p).ok().and_then(paper)).collect();
    (notebook, pages)
}

pub fn read(paper: &Dictionary) -> Option<Paper> {
    let color = |key: &[u8]| {
        let part = |c: &Object| c.as_i64().ok().and_then(|c| u8::try_from(c).ok());
        match paper.get(key).and_then(Object::as_array).ok()?.as_slice() {
            [r, g, b] => Some(Color { r: part(r)?, g: part(g)?, b: part(b)? }),
            _ => None,
        }
    };
    let pattern = Pattern::from_id(std::str::from_utf8(paper.get(b"Pattern").and_then(Object::as_str).ok()?).ok()?)?;
    Some(Paper {
        pattern,
        spacing: crate::load::value(paper.get(b"Spacing").ok()?)?,
        margin: paper.get(b"Margin").and_then(Object::as_bool).ok()?,
        lines: color(b"Lines")?,
        sheet: color(b"Sheet")?,
    })
}

/// What is printed on the pages, which they can share.
fn add_print(doc: &mut Document, paper: Paper, size: Size) -> Result<ObjectId, Error> {
    // Writing to a String can't fail.
    let mut draw = String::from("1 J\n");
    let part = |c: u8| f64::from(c) / 255.0;
    let Color { r, g, b } = paper.sheet;
    if (r, g, b) != (255, 255, 255) {
        let _ = writeln!(draw, "{:.3} {:.3} {:.3} rg 0 0 {:.2} {:.2} re f", part(r), part(g), part(b), size.width, size.height);
    }
    for rule in paper.rules(size) {
        let [r, g, b] = [rule.color.r, rule.color.g, rule.color.b].map(part);
        let _ = writeln!(draw, "{r:.3} {g:.3} {b:.3} RG {:.2} w", rule.width);
        for l in rule.lines {
            let _ = writeln!(draw, "{:.2} {:.2} m {:.2} {:.2} l", l.p0.x, l.p0.y, l.p1.x, l.p1.y);
        }
        draw.push_str("S\n");
    }
    let mut content = Stream::new(dictionary! {}, draw.into_bytes());
    content.compress()?;
    Ok(doc.add_object(content))
}

fn add_page(doc: &mut Document, tree: ObjectId, print: ObjectId, paper: Paper, size: Size) -> ObjectId {
    let sheet: Vec<Object> = [0.0, 0.0, size.width, size.height].map(Object::Real).into();
    // Everything that a page could inherit is set, so that rotation or
    // cropping in the rest of the document doesn't reach it.
    doc.add_object(dictionary! {
        "Type" => "Page",
        "Parent" => tree,
        "MediaBox" => sheet.clone(),
        "CropBox" => sheet,
        "Rotate" => 0,
        "Resources" => Dictionary::new(),
        "Contents" => print,
        "InkleafPaper" => describe(paper),
    })
}
