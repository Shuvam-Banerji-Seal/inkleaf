//! Writes annotations as an incremental update: the original bytes stay as
//! they are, and new objects go after them.

use crate::Error;
use inkleaf_core::{Annotation, Blend, Color, Content, Label, Paint, Sheet};
use kurbo::{BezPath, PathEl, Rect};
use lopdf::{Dictionary, Document, IncrementalDocument, Object, ObjectId, Stream, dictionary};
use std::{collections::BTreeMap, fmt::Write};

/// Where the ink starts, in the trailer of files that have some.
pub const BASE: &str = "InkleafBase";

/// Annotation flags: also show it on paper, and don't let it be moved.
const PRINT: i64 = 4;
const READ_ONLY: i64 = 64;
const LOCKED: i64 = 128;

pub fn append<'a>(original: &[u8], page_count: usize, annotations: impl IntoIterator<Item = &'a Annotation>) -> Result<Vec<u8>, Error> {
    let mut by_page: BTreeMap<usize, Vec<&Annotation>> = BTreeMap::new();
    for a in annotations {
        by_page.entry(a.page).or_default().push(a);
    }
    if by_page.is_empty() {
        return Ok(original.to_vec());
    }

    let previous = Document::load_mem(original)?;
    let pages: Vec<ObjectId> = previous.page_iter().collect();
    // Two libraries read the file. If they disagree about its pages, ink
    // could end up on the wrong one.
    if pages.len() != page_count {
        return Err(Error::PagesDiffer);
    }

    let mut doc = IncrementalDocument::create_from(original.to_vec(), previous);
    // The drawings of paper, which are large and often the same.
    let mut papers = Vec::new();
    for (page, mut list) in by_page {
        let page = *pages.get(page).ok_or(Error::PagesDiffer)?;
        // Paper below highlights, and those below ink, as on the screen.
        list.sort_by_key(|a| a.content.level());
        let mut added = Vec::new();
        for a in list {
            // A little more room for soft edges.
            if let Some(bounds) = a.content.bounds().map(|b| b.inflate(0.5, 0.5)) {
                added.push(add(&mut doc.new_document, page, &a.content, bounds, &mut papers)?.into());
            }
        }
        attach(&mut doc, page, added)?;
    }
    // Everything after this many bytes is ink, which load.rs can take out.
    doc.new_document.trailer.set(BASE, original.len() as i64);
    let mut out = Vec::new();
    doc.save_to(&mut out).map_err(lopdf::Error::from)?;
    Ok(out)
}

/// Adds to the page's list of annotations, which may be missing, written into
/// the page, or an object of its own.
fn attach(doc: &mut IncrementalDocument, page: ObjectId, added: Vec<Object>) -> Result<(), Error> {
    doc.opt_clone_object_to_new_document(page)?;
    let list = doc.new_document.get_dictionary(page)?.get(b"Annots").and_then(Object::as_reference).ok();
    if let Some(list) = list {
        doc.opt_clone_object_to_new_document(list)?;
        if let Ok(list) = doc.new_document.get_object_mut(list)?.as_array_mut() {
            list.extend(added);
            return Ok(());
        }
    }
    let page = doc.new_document.get_dictionary_mut(page)?;
    match page.get_mut(b"Annots").and_then(Object::as_array_mut) {
        Ok(list) => list.extend(added),
        Err(_) => page.set("Annots", added),
    }
    Ok(())
}

/// Drawings that can be used again, by what they show.
type Known = Vec<(Sheet, ObjectId)>;

fn add(doc: &mut Document, page: ObjectId, content: &Content, bounds: Rect, papers: &mut Known) -> Result<ObjectId, Error> {
    let rect: Vec<Object> = [bounds.x0, bounds.y0, bounds.x1, bounds.y1].map(real).into();
    let known = if let Content::Sheet(s) = content { papers.iter().find(|(known, _)| known == s).map(|(_, id)| *id) } else { None };
    let look = match known {
        Some(id) => id,
        None => {
            let look = appearance(&content.paints(), rect.clone())?;
            doc.add_object(look)
        }
    };
    let mut own = dictionary! { "Version" => 1, "Bounds" => rect.clone() };
    let mut annotation = dictionary! {
        "Type" => "Annot",
        "Rect" => rect,
        "P" => page,
        "F" => PRINT,
        "AP" => dictionary! { "N" => look },
    };
    match content {
        Content::Ink(stroke) => {
            let (style, points) = (stroke.style, stroke.points());
            let Color { r, g, b } = style.color;
            annotation.set("Subtype", "Ink");
            annotation.set("C", [r, g, b].map(|c| real(f64::from(c) / 255.0)).to_vec());
            // A PDF has no place for pressure here. Viewers draw the
            // appearance instead, which has the real widths.
            let path: Vec<Object> = points.iter().flat_map(|p| [short(p.pos.x), short(p.pos.y)]).collect();
            annotation.set("InkList", vec![Object::Array(path)]);
            annotation.set("BS", dictionary! { "W" => real(style.width) });
            own.set("Brush", text(style.brush.id()));
            own.set("Width", real(style.width));
            own.set("Opacity", real(style.opacity));
            own.set("Pressure", points.iter().map(|p| short(p.pressure)).collect::<Vec<_>>());
        }
        Content::Node(node) => {
            annotation.set("Subtype", "Stamp");
            own.set("Kind", text("node"));
            own.set("Id", node.id.0 as i64);
            own.set("Shape", text(node.shape.id()));
            own.set("Center", numbers([node.center.x, node.center.y]));
            own.set("Size", numbers([node.size.width, node.size.height]));
            own.set("Fill", text(node.fill.id()));
            line_look(&mut own, node.color, node.width, node.turn);
            label(&mut annotation, &mut own, node.label.as_ref());
        }
        Content::Connector(line) => {
            annotation.set("Subtype", "Stamp");
            own.set("Kind", text("connector"));
            for (key, end) in [("From", line.from), ("To", line.to)] {
                own.set(key, numbers([end.at.x, end.at.y, end.out.x, end.out.y]));
                if let Some(node) = end.node {
                    own.set(format!("{key}Node"), node.0 as i64);
                }
            }
            own.set("Route", text(line.route.id()));
            own.set("Tips", text(line.tips.id()));
            own.set("Dashed", line.dashed);
            line_look(&mut own, line.color, line.width, line.turn);
            label(&mut annotation, &mut own, line.label.as_ref());
        }
        Content::Sheet(sheet) => {
            if known.is_none() {
                papers.push((sheet.clone(), look));
            }
            annotation.set("Subtype", "Stamp");
            annotation.set("F", PRINT | READ_ONLY | LOCKED);
            own.set("Kind", text("sheet"));
            own.set("Paper", crate::paper::describe(sheet.paper));
            own.set("Size", numbers([sheet.size.width, sheet.size.height]));
            own.set("Place", numbers(sheet.place.as_coeffs()));
            own.set("Covers", sheet.covers);
        }
    }
    // For ourselves, to go on editing later. See load.rs.
    annotation.set("Inkleaf", own);
    Ok(doc.add_object(annotation))
}

fn line_look(own: &mut Dictionary, color: Color, width: f64, turn: f64) {
    own.set("Color", numbers([color.r, color.g, color.b].map(f64::from)));
    own.set("Width", real(width));
    own.set("Turn", real(turn));
}

/// Other apps show the text of an annotation as its note, and can search it.
fn label(annotation: &mut Dictionary, own: &mut Dictionary, label: Option<&Label>) {
    if let Some(label) = label {
        annotation.set("Contents", lopdf::text_string(&label.text));
        own.set("Text", lopdf::text_string(&label.text));
        own.set("TextSize", real(label.size));
    }
}

/// The drawing that viewers show, in the coordinates of the page.
fn appearance(paints: &[Paint], bounds: Vec<Object>) -> Result<Stream, Error> {
    let mut looks = Dictionary::new();
    // Writing to a String can't fail.
    let mut draw = String::from("1 J 1 j\n");
    for (i, paint) in paints.iter().enumerate() {
        let [r, g, b] = [paint.color.r, paint.color.g, paint.color.b].map(|c| f64::from(c) / 255.0);
        let blend = match paint.blend {
            Blend::Normal => "Normal",
            Blend::Multiply => "Multiply",
            Blend::Screen => "Screen",
            Blend::Difference => "Difference",
        };
        let plain = |p: &Paint| p.blend == Blend::Normal && p.opacity >= 1.0;
        if !paints.iter().all(plain) {
            let name = format!("Look{i}");
            looks.set(name.as_str(), dictionary! { "BM" => blend, "CA" => real(paint.opacity), "ca" => real(paint.opacity) });
            let _ = writeln!(draw, "/{name} gs");
        }
        match paint.pen {
            None => {
                let _ = writeln!(draw, "{r:.3} {g:.3} {b:.3} rg");
                write_path(&mut draw, &paint.path);
                draw.push_str("f\n");
            }
            Some((width, dashed)) => {
                let [on, off] = Paint::dashes(width);
                let dash = if dashed { format!("[{on:.2} {off:.2}]") } else { "[]".into() };
                let _ = writeln!(draw, "{r:.3} {g:.3} {b:.3} RG {width:.2} w {dash} 0 d");
                write_path(&mut draw, &paint.path);
                draw.push_str("S\n");
            }
        }
    }
    let mut resources = Dictionary::new();
    if !looks.is_empty() {
        resources.set("ExtGState", looks);
    }
    let form = dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => bounds, "Resources" => resources };
    let mut stream = Stream::new(form, draw.into_bytes());
    stream.compress()?;
    Ok(stream)
}

fn text(id: &str) -> Object {
    Object::string_literal(id)
}

fn numbers<const N: usize>(values: [f64; N]) -> Vec<Object> {
    values.map(|v| Object::Real((v * 1e6).round() / 1e6)).into()
}

fn write_path(draw: &mut String, path: &BezPath) {
    for step in path {
        let _ = match step {
            PathEl::MoveTo(p) => writeln!(draw, "{:.2} {:.2} m", p.x, p.y),
            PathEl::LineTo(p) => writeln!(draw, "{:.2} {:.2} l", p.x, p.y),
            // Outlines have none of these, but close is better than missing.
            PathEl::QuadTo(a, p) => writeln!(draw, "{0:.2} {1:.2} {0:.2} {1:.2} {2:.2} {3:.2} c", a.x, a.y, p.x, p.y),
            PathEl::CurveTo(a, b, p) => writeln!(draw, "{:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c", a.x, a.y, b.x, b.y, p.x, p.y),
            PathEl::ClosePath => writeln!(draw, "h"),
        };
    }
}

/// For long lists, where every digit counts.
fn short(value: f64) -> Object {
    Object::Real((value * 100.0).round() / 100.0)
}

fn real(value: f64) -> Object {
    // A thousandth of a point is finer than any screen or printer.
    Object::Real((value * 1000.0).round() / 1000.0)
}
