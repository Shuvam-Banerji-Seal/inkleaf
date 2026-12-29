//! Turns text into outlines, which then need no fonts to be shown or saved.

use gtk::{cairo, pango};
use inkleaf_core::{Content, Label, Node, NodeShape};
use kurbo::{BezPath, Point, Shape, Size};

/// Letters are set this much larger and scaled down again, for exact outlines.
const FINE: f64 = 16.0;
/// Between text and the edge of its box.
const ROOM: f64 = 8.0;
/// Text boxes grow up to this width by themselves.
const WIDEST: f64 = 280.0;

/// Sets text in lines of this width at most. Returns the size of its place,
/// which includes the space around the letters.
fn set(text: &str, size: f64, width: Option<f64>, align: pango::Alignment) -> Option<(BezPath, Size)> {
    let surface = cairo::ImageSurface::create(cairo::Format::A8, 1, 1).ok()?;
    let cr = cairo::Context::new(&surface).ok()?;
    let layout = pangocairo::functions::create_layout(&cr);
    let mut exact = cairo::FontOptions::new().ok()?;
    exact.set_hint_style(cairo::HintStyle::None);
    exact.set_hint_metrics(cairo::HintMetrics::Off);
    pangocairo::functions::context_set_font_options(&layout.context(), Some(&exact));
    let units = |points: f64| (points * FINE * f64::from(pango::SCALE)).round() as i32;
    let mut font = pango::FontDescription::from_string("Sans");
    font.set_absolute_size(f64::from(units(size)));
    layout.set_font_description(Some(&font));
    layout.set_alignment(align);
    if let Some(width) = width {
        layout.set_width(units(width.max(size)));
        layout.set_wrap(pango::WrapMode::WordChar);
    }
    layout.set_text(text);
    let (_, place) = layout.extents();
    let points = |units: i32| f64::from(units) / f64::from(pango::SCALE) / FINE;
    let area = Size::new(points(place.width()), points(place.height()));
    let middle = Point::new(points(place.x()) + area.width / 2.0, points(place.y()) + area.height / 2.0);

    pangocairo::functions::layout_path(&cr, &layout);
    let at = |(x, y): (f64, f64)| Point::new(x / FINE - middle.x, middle.y - y / FINE);
    let mut path = BezPath::new();
    for step in cr.copy_path().ok()?.iter() {
        match step {
            cairo::PathSegment::MoveTo(p) => path.move_to(at(p)),
            // Cairo begins with a line if nothing was drawn before.
            cairo::PathSegment::LineTo(p) if path.elements().is_empty() => path.move_to(at(p)),
            cairo::PathSegment::LineTo(p) => path.line_to(at(p)),
            cairo::PathSegment::CurveTo(a, b, p) => path.curve_to(at(a), at(b), at(p)),
            cairo::PathSegment::ClosePath if path.elements().is_empty() => {}
            cairo::PathSegment::ClosePath => path.close_path(),
        }
    }
    Some((path, area))
}

/// Text for a line between nodes.
pub fn label(text: &str, size: f64) -> Option<Label> {
    let text = text.trim_end();
    if text.is_empty() {
        return None;
    }
    let (path, _) = set(text, size, Some(160.0), pango::Alignment::Center)?;
    Some(Label { text: text.into(), size, path: centred(path) })
}

/// Lines are as wide as they may be, so the letters can be off the middle.
fn centred(path: BezPath) -> BezPath {
    let middle = path.bounding_box().center();
    kurbo::Affine::translate((-middle.x, 0.0)) * path
}

/// Gives a node this text, and more room if it needs it.
pub fn write(mut node: Node, text: &str, size: f64) -> Node {
    let text = text.trim_end();
    node.label = None;
    if text.is_empty() {
        return node;
    }
    let share = node.shape.text_share();
    let place = match node.shape {
        NodeShape::Person => set(text, size, Some(160.0), pango::Alignment::Center),
        NodeShape::Text => {
            let natural = set(text, size, None, pango::Alignment::Left).map_or(0.0, |(_, area)| area.width);
            node.size.width = node.size.width.max((natural + 1.0).min(WIDEST));
            set(text, size, Some(node.size.width), pango::Alignment::Left)
        }
        _ => set(text, size, Some(node.size.width * share.width - ROOM), pango::Alignment::Center),
    };
    let Some((path, area)) = place else { return node };
    let path = match node.shape {
        // Begins at the left edge.
        NodeShape::Text => kurbo::Affine::translate(((area.width - node.size.width) / 2.0, 0.0)) * path,
        NodeShape::Person => centred(path),
        _ => centred(path),
    };
    node.size.height = match node.shape {
        NodeShape::Text => area.height,
        NodeShape::Person => node.size.height,
        _ => node.size.height.max((area.height + ROOM) / share.height),
    };
    node.label = Some(Label { text: text.into(), size, path });
    node
}

/// Sets the text of a node or line again, after its size or the file changed.
pub fn refresh(content: Content) -> Content {
    match content {
        Content::Node(node) => match node.label.clone() {
            Some(old) => Content::Node(write(node, &old.text, old.size)),
            None => Content::Node(node),
        },
        Content::Connector(mut line) => {
            line.label = line.label.and_then(|old| label(&old.text, old.size));
            Content::Connector(line)
        }
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use inkleaf_core::{Color, Fill, NodeId};

    fn node(shape: NodeShape) -> Node {
        let color = Color { r: 0, g: 0, b: 0 };
        Node {
            id: NodeId(1),
            shape,
            center: Point::ZERO,
            size: shape.usual_size(),
            turn: 0.0,
            color,
            width: 1.0,
            fill: Fill::None,
            label: None,
        }
    }

    #[test]
    fn text_fits_its_box_and_makes_room() {
        for shape in NodeShape::ALL.into_iter().filter(|s| *s != NodeShape::Person) {
            for text in ["Yes", "A longer sentence that needs a few lines to fit into the box", "one\ntwo\nthree\nfour\nfive\nsix"] {
                let n = write(node(shape), text, 11.0);
                let letters = n.label.as_ref().unwrap().path.bounding_box();
                assert!(letters.width() > 5.0 && letters.width() <= n.size.width + 0.5, "{shape:?}: {letters:?} in {:?}", n.size);
                assert!(letters.height() <= n.size.height, "{shape:?}: {letters:?} in {:?}", n.size);
            }
        }
    }

    #[test]
    fn size_is_in_points_and_text_goes_up() {
        let tall = |size| label("H", size).unwrap().path.bounding_box().height();
        assert!((tall(20.0) / tall(10.0) - 2.0).abs() < 0.02 && (6.0..9.0).contains(&tall(10.0)), "{}", tall(10.0));
        // The dot of an i is above its stem, with y pointing up.
        let dot = label("i", 100.0).unwrap().path;
        let parts: Vec<_> = dot.elements().split_inclusive(|e| matches!(e, kurbo::PathEl::ClosePath)).map(|p| p.bounding_box()).collect();
        let small = parts.iter().min_by(|a, b| a.height().total_cmp(&b.height())).unwrap();
        assert!(parts.iter().all(|p| p.y1 <= small.y1));
    }

    #[test]
    fn empty_text_is_no_label() {
        assert!(label(" \n", 11.0).is_none());
        assert!(write(node(NodeShape::Process), "", 11.0).label.is_none());
    }

    #[test]
    fn setting_it_again_changes_nothing() {
        let n = Content::Node(write(node(NodeShape::Decision), "Did it work?", 11.0));
        assert_eq!(refresh(n.clone()), n);
    }
}
