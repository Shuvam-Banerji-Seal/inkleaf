//! Takes ink that Inkleaf saved out of a PDF again.

use crate::save::BASE;
use inkleaf_core::{Brush, Color, Connector, Content, End, Fill, InkStyle, Label, Node, NodeId, NodeShape, Route, Sheet, Stroke, Tips};
use kurbo::{Affine, BezPath, Point, Size, Vec2};
use lopdf::{Dictionary, Document, IncrementalDocument, Object, ObjectId};

/// Ink, with the page that each piece is on.
pub type PlacedInk = Vec<(usize, Content)>;

/// The PDF without our ink, and the ink with its pages. Nothing if there is
/// none, or if it can't be taken out cleanly.
pub fn take_out_ink(data: &[u8]) -> Option<(Vec<u8>, PlacedInk)> {
    // Most files have none, and this is much quicker than reading them again.
    if !contains(data, b"/Inkleaf") {
        return None;
    }
    let doc = Document::load_mem(data).ok()?;
    let mut ink = Vec::new();
    let mut found: Vec<(ObjectId, Vec<ObjectId>)> = Vec::new();
    let mut changed_elsewhere = false;
    for (index, page) in doc.page_iter().enumerate() {
        let mut here = Vec::new();
        for id in annotations(&doc, page).iter().filter_map(|a| a.as_reference().ok()) {
            let Ok(annotation) = doc.get_dictionary(id) else { continue };
            if !annotation.has(b"Inkleaf") {
                continue;
            }
            match read(annotation) {
                Some(content) => {
                    ink.push((index, content));
                    here.push(id);
                }
                None => changed_elsewhere = true,
            }
        }
        found.push((page, here));
    }
    if ink.is_empty() {
        return None;
    }

    // The ink is the end of the file, unless another app wrote after it. Then
    // what came before is exactly the original.
    let base = doc.trailer.get(BASE.as_bytes()).and_then(Object::as_i64).ok().and_then(|n| usize::try_from(n).ok());
    if let Some((original, rest)) = base.and_then(|n| data.split_at_checked(n))
        && !changed_elsewhere
        && count(rest, b"startxref") == 1
    {
        return Some((original.to_vec(), ink));
    }
    Some((without(data, doc, &found).ok()?, ink))
}

/// The same file with these annotations off their pages.
fn without(data: &[u8], doc: Document, found: &[(ObjectId, Vec<ObjectId>)]) -> lopdf::Result<Vec<u8>> {
    let mut doc = IncrementalDocument::create_from(data.to_vec(), doc);
    doc.new_document.trailer.remove(BASE.as_bytes());
    for (page, gone) in found.iter().filter(|(_, gone)| !gone.is_empty()) {
        let mut list = annotations(doc.get_prev_documents(), *page).to_vec();
        list.retain(|a| a.as_reference().map_or(true, |id| !gone.contains(&id)));
        doc.opt_clone_object_to_new_document(*page)?;
        doc.new_document.get_dictionary_mut(*page)?.set("Annots", list);
    }
    let mut out = Vec::new();
    doc.save_to(&mut out)?;
    Ok(out)
}

fn annotations(doc: &Document, page: ObjectId) -> &[Object] {
    let list = doc.get_dictionary(page).and_then(|p| p.get(b"Annots")).and_then(|a| doc.dereference(a));
    list.ok().and_then(|(_, list)| list.as_array().ok()).map_or(&[], Vec::as_slice)
}

fn number(from: &Dictionary, key: &str) -> Option<f64> {
    from.get(key.as_bytes()).ok().and_then(value).filter(|n| n.is_finite())
}

fn numbers<const N: usize>(from: &Dictionary, key: &str) -> Option<[f64; N]> {
    list(from, key)?.try_into().ok()
}

fn list(from: &Dictionary, key: &str) -> Option<Vec<f64>> {
    from.get(key.as_bytes()).and_then(Object::as_array).ok()?.iter().map(value).collect()
}

fn name<'a>(from: &'a Dictionary, key: &str) -> Option<&'a str> {
    std::str::from_utf8(from.get(key.as_bytes()).and_then(Object::as_str).ok()?).ok()
}

fn flag(from: &Dictionary, key: &str) -> Option<bool> {
    from.get(key.as_bytes()).and_then(Object::as_bool).ok()
}

fn color(from: &Dictionary) -> Option<Color> {
    let [r, g, b] = numbers::<3>(from, "Color")?.map(|c| c.clamp(0.0, 255.0) as u8);
    Some(Color { r, g, b })
}

/// The text of a label. Its letters have to be drawn anew.
fn label(own: &Dictionary) -> Option<Label> {
    let text = lopdf::decode_text_string(own.get(b"Text").ok()?).ok()?;
    Some(Label { text, size: number(own, "TextSize")?, path: BezPath::new() })
}

fn read(annotation: &Dictionary) -> Option<Content> {
    let own = annotation.get(b"Inkleaf").and_then(Object::as_dict).ok()?;
    if number(own, "Version")? != 1.0 {
        return None;
    }
    let content = match name(own, "Kind") {
        None => Content::Ink(read_ink(annotation, own)?),
        Some("node") => {
            let ([x, y], [width, height]) = (numbers(own, "Center")?, numbers(own, "Size")?);
            Content::Node(Node {
                id: NodeId(number(own, "Id")? as u64),
                shape: NodeShape::from_id(name(own, "Shape")?)?,
                center: Point::new(x, y),
                size: Size::new(width, height),
                turn: number(own, "Turn")?,
                color: color(own)?,
                width: number(own, "Width")?,
                fill: Fill::from_id(name(own, "Fill")?)?,
                label: label(own),
            })
        }
        Some("connector") => {
            let end = |key: &str| {
                let [x, y, out_x, out_y] = numbers(own, key)?;
                let node = number(own, &format!("{key}Node")).map(|n| NodeId(n as u64));
                Some(End { at: Point::new(x, y), out: Vec2::new(out_x, out_y), node })
            };
            Content::Connector(Connector {
                from: end("From")?,
                to: end("To")?,
                route: Route::from_id(name(own, "Route")?)?,
                tips: Tips::from_id(name(own, "Tips")?)?,
                dashed: flag(own, "Dashed")?,
                color: color(own)?,
                width: number(own, "Width")?,
                turn: number(own, "Turn")?,
                label: label(own),
            })
        }
        Some("sheet") => {
            let [width, height] = numbers(own, "Size")?;
            Content::Sheet(Sheet {
                paper: crate::paper::read(own.get(b"Paper").and_then(Object::as_dict).ok()?)?,
                size: Size::new(width, height),
                place: Affine::new(numbers(own, "Place")?),
                covers: flag(own, "Covers")?,
            })
        }
        Some(_) => return None,
    };
    // Other apps can move or restyle annotations without knowing about our
    // part. What they show then is right, and ours is out of date.
    let rect: [f64; 4] = numbers(annotation, "Rect")?;
    let ours = numbers::<4>(own, "Bounds").or_else(|| {
        // The first version didn't write them.
        let b = content.bounds()?.inflate(0.5, 0.5);
        Some([b.x0, b.y0, b.x1, b.y1])
    })?;
    ours.iter().zip(rect).all(|(a, b)| (a - b).abs() < 0.1).then_some(content)
}

fn read_ink(annotation: &Dictionary, own: &Dictionary) -> Option<Stroke> {
    let brush = Brush::from_id(name(own, "Brush")?)?;
    let [r, g, b] = numbers::<3>(annotation, "C")?.map(|c| (c * 255.0).round() as u8);
    let style = InkStyle { brush, color: Color { r, g, b }, width: number(own, "Width")?, opacity: number(own, "Opacity")? };
    let mut stroke = Stroke::new(style);
    let paths = annotation.get(b"InkList").and_then(Object::as_array).ok()?;
    let path: Vec<f64> = paths.first()?.as_array().ok()?.iter().filter_map(value).collect();
    let pressure = list(own, "Pressure").filter(|p| p.len() * 2 == path.len())?;
    for ([x, y], pressure) in path.as_chunks().0.iter().zip(pressure) {
        stroke.push(Point::new(*x, *y), pressure);
    }
    (!stroke.points().is_empty()).then_some(stroke)
}

pub fn value(object: &Object) -> Option<f64> {
    match object {
        Object::Integer(i) => Some(*i as f64),
        Object::Real(r) => Some(*r),
        _ => None,
    }
}

pub fn contains(data: &[u8], text: &[u8]) -> bool {
    data.windows(text.len()).any(|w| w == text)
}

fn count(data: &[u8], text: &[u8]) -> usize {
    data.windows(text.len()).filter(|w| *w == text).count()
}
