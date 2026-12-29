//! Placing nodes, connecting them, and keeping them in line.

use super::{Canvas, input::Gesture, page_to_area, to_graphene};
use crate::{
    text,
    tools::{Part, Tool},
};
use adw::prelude::*;
use gtk::subclass::prelude::*;
use inkleaf_core::{Annotation, Connector, Content, End, Node, NodeId, NodeShape, Template, template};
use kurbo::{Affine, Line, Point, Rect, Size, Vec2};
use std::collections::HashMap;

/// The arrows around a selected node, in pixels.
const ARROW: f64 = 10.0;
const ARROW_AWAY: f64 = 24.0;
/// How close things have to be to line up, in pixels.
const NEAR: f64 = 5.0;
/// Between a node and the next one that an arrow adds, in points.
const GAP: f64 = 46.0;
/// A line attaches to a node if it ends this close to it, in pixels.
const REACH: f64 = 26.0;

impl Canvas {
    /// How far a page is turned in its file, compared to how it is shown.
    fn turn(&self, page: usize) -> f64 {
        let back = self.pdf().pages()[page].to_view.inverse();
        (back * Point::new(1.0, 0.0) - back * Point::ORIGIN).atan2()
    }

    fn new_node(&self, page: usize, shape: NodeShape, center: Point, size: Size) -> Node {
        let (tools, style) = (self.tools(), self.tools().diagram_style());
        let id = self.imp().layer.borrow_mut().next_node();
        Node { id, shape, center, size, turn: self.turn(page), color: style.color, width: style.width, fill: tools.fill.get(), label: None }
    }

    fn new_line(&self, page: usize, from: End, to: End) -> Connector {
        let (tools, style) = (self.tools(), self.tools().diagram_style());
        let (route, tips, dashed) = (tools.route.get(), tools.tips.get(), tools.dashed.get());
        Connector { from, to, route, tips, dashed, color: style.color, width: style.width, turn: self.turn(page), label: None }
    }

    /// Adds parts of a diagram as one step for undo, and selects one of them.
    fn add_parts(&self, page: usize, parts: Vec<Content>, select: usize) {
        let ids = {
            let mut layer = self.imp().layer.borrow_mut();
            layer.start_group();
            let ids = layer.add_all(page, parts);
            layer.settle(page);
            layer.end_group();
            ids
        };
        self.edited(page);
        self.select(page, ids.get(select).copied().into_iter().collect());
    }

    /// The node that a line attaches to if it ends here: the one under this
    /// position, or else the nearest one close by.
    fn node_near(&self, page: usize, at: Point, not: Option<NodeId>) -> Option<Node> {
        let (there, scale) = (self.to_user(page) * at, self.imp().scale.get());
        let layer = self.imp().layer.borrow();
        let node = |a: &Annotation| if let Content::Node(n) = &a.content { Some(n.clone()) } else { None };
        let nodes = layer.on_page(page).filter_map(node).filter(|n| Some(n.id) != not);
        let away = |n: &Node| (0..=4).map(|i| f64::from(i) / 4.0 * REACH).find(|room| n.contains(there, room / scale));
        // The last one is on top, so it wins if several are as close.
        nodes.filter_map(|n| Some((away(&n)?, n))).reduce(|a, b| if b.0 <= a.0 { b } else { a }).map(|(_, n)| n)
    }

    /// From the canvas to PDF user space, also beyond the edge of the page.
    pub(super) fn to_user(&self, page: usize) -> Affine {
        page_to_area(&self.pdf().pages()[page], self.layout().pages[page]).inverse()
    }

    fn selected_node(&self) -> Option<(usize, Node)> {
        let page = self.imp().selection.borrow().as_ref()?.page;
        match self.selected().as_slice() {
            [Content::Node(n)] => Some((page, n.clone())),
            _ => None,
        }
    }

    /// Where the arrows are that add the next node, and which way they point.
    fn arrows(&self) -> Vec<(Point, Vec2)> {
        if self.selected_node().is_none_or(|(_, n)| n.shape == NodeShape::Text) {
            return vec![];
        }
        let Some(area) = self.selected_area() else { return vec![] };
        let (middle, half) = (area.center(), area.size() / 2.0);
        // On the canvas y points down, and on the page it points up.
        [(1.0, 0.0), (0.0, -1.0), (-1.0, 0.0), (0.0, 1.0)]
            .map(|(x, y)| (middle + Vec2::new(x * (half.width + ARROW_AWAY), y * (half.height + ARROW_AWAY)), Vec2::new(x, -y)))
            .into()
    }

    /// The ends of a line that is selected by itself, on the canvas.
    pub(super) fn line_ends(&self) -> Option<(usize, Connector, [Point; 2])> {
        let page = self.imp().selection.borrow().as_ref()?.page;
        let [Content::Connector(line)] = &self.selected()[..] else { return None };
        let there = self.to_user(page).inverse();
        Some((page, line.clone(), [there * line.from.at, there * line.to.at]))
    }

    /// What the pen does with parts of a diagram, if it goes down on any.
    pub(super) fn start_on_diagram(&self, at: Point) -> Option<Gesture> {
        if let Some((_, out)) = self.arrows().into_iter().find(|(arrow, _)| arrow.distance(at) < ARROW + 5.0) {
            let (page, node) = self.selected_node()?;
            return Some(Gesture::Link { page, from: End::on(&node), start: at, at, next: Some((node, out)) });
        }
        if let Some((page, line, ends)) = self.line_ends()
            && let Some(first) = ends.iter().position(|end| end.distance(at) < 18.0).map(|i| i == 0)
        {
            return Some(Gesture::Attach { page, line, first, at });
        }
        if let Some(gesture) = self.start_changing(at) {
            return Some(gesture);
        }
        let connecting = self.tools().active() == Tool::Diagram && self.tools().part.get() == Part::Connector;
        if connecting {
            let page = self.layout().page_at(at)?;
            let from = self.node_near(page, at, None).map_or_else(|| End::free(self.to_user(page) * at), |node| End::on(&node));
            return Some(Gesture::Link { page, from, start: at, at, next: None });
        }
        // Anything but ink can be taken at once, without selecting it first.
        let page = self.layout().page_at(at)?;
        let (there, radius) = (self.to_user(page) * at, 5.0 / self.imp().scale.get());
        let part = |a: &&Annotation| matches!(a.content, Content::Node(_) | Content::Connector(_)) && a.content.touches(there, radius);
        let id = self.imp().layer.borrow().on_page(page).filter(part).last().map(|a| a.id)?;
        self.select(page, vec![id]);
        Some(Gesture::Move { start: at, by: Affine::IDENTITY })
    }

    /// Begins a new node. It gets its size by dragging, or by a tap.
    pub(super) fn start_node(&self, page: usize, shape: NodeShape, at: Point) -> Gesture {
        self.clear_selection();
        let node = self.new_node(page, shape, self.to_user(page) * at, Size::ZERO);
        Gesture::Place { page, start: at, node }
    }

    /// The node between two corners on the canvas.
    pub(super) fn stretched(&self, page: usize, node: &Node, from: Point, to: Point) -> Node {
        let scale = self.imp().scale.get();
        let size = Size::new((to.x - from.x).abs() / scale, (to.y - from.y).abs() / scale);
        let node = Node {
            center: self.to_user(page) * from.midpoint(to),
            size: Size::new(size.width.max(10.0), size.height.max(10.0)),
            ..node.clone()
        };
        match text::refresh(Content::Node(node.clone())) {
            Content::Node(node) => node,
            _ => node,
        }
    }

    pub(super) fn finish_node(&self, page: usize, start: Point, node: Node) {
        // A tap, or a hand that wasn't quite still. The pen went as far beyond
        // the middle of the node as it was from there at the start.
        let middle = self.to_user(page).inverse() * node.center;
        let tapped = 2.0 * middle.distance(start) < 14.0;
        let node = if tapped { Node { size: node.shape.usual_size(), center: self.snapped_user(page, start), ..node } } else { node };
        self.add_parts(page, vec![Content::Node(node)], 0);
        self.emit_by_name::<()>("label", &[&true]);
    }

    /// What a line from here would add if it ended now: the line, and before
    /// it the node that comes with it, if there is none to attach to.
    fn link_parts(&self, page: usize, from: End, start: Point, at: Point, next: Option<&(Node, Vec2)>, id: NodeId) -> Vec<Content> {
        let moved = start.distance(at) > 12.0;
        let there = self.to_user(page) * at;
        let target = self.node_near(page, at, from.node).filter(|_| moved || next.is_none());
        self.imp().target.set(target.as_ref().map(|n| self.area_of(page, n)));
        let mut nodes = self.nodes(page);
        let mut parts = Vec::new();
        let to = match (target, next) {
            (Some(target), _) => End::on(&target),
            (None, Some((node, out))) => {
                let new = self.next_node(node, *out, moved.then_some(there), id, &nodes);
                let to = End::on(&new);
                nodes.insert(id, new.clone());
                parts.push(Content::Node(new));
                to
            }
            (None, None) if moved => End::free(there),
            (None, None) => return parts,
        };
        let mut line = self.new_line(page, from, to);
        if let Some((node, _)) = next {
            (line.color, line.width) = (node.color, node.width);
        }
        line.settle(|id| nodes.get(&id));
        parts.push(Content::Connector(line));
        parts
    }

    /// The node that an arrow adds. It is of the kind that is picked, and goes
    /// where the pen went, or beside the node where there is room.
    fn next_node(&self, node: &Node, out: Vec2, place: Option<Point>, id: NodeId, others: &HashMap<NodeId, Node>) -> Node {
        let shape = match self.tools().part.get() {
            Part::Node(shape) if shape != NodeShape::Text => shape,
            _ => node.shape,
        };
        let size = if shape == node.shape { node.size } else { shape.usual_size() };
        let turned = |v: Vec2| (Affine::rotate(node.turn) * v.to_point()).to_vec2();
        let half = |s: Size| if out.x == 0.0 { s.height / 2.0 } else { s.width / 2.0 };
        let mut new = Node { id, shape, size, label: None, ..node.clone() };
        new.center = place.unwrap_or(node.center + turned(out * (half(node.size) + GAP + half(size))));
        if place.is_none() {
            // Next to others that are there already, like branches of a tree.
            let along = if out.x == 0.0 { Vec2::new(size.width + GAP / 2.0, 0.0) } else { Vec2::new(0.0, -(size.height + GAP / 2.0)) };
            let bounds = |n: &Node| kurbo::Shape::bounding_box(&n.outline());
            let taken = |n: &Node| others.values().any(|o| !bounds(o).intersect(bounds(n)).is_zero_area());
            for _ in 0..20 {
                if !taken(&new) {
                    break;
                }
                new.center += turned(along);
            }
        }
        new
    }

    pub(super) fn finish_link(&self, page: usize, from: End, start: Point, at: Point, next: Option<(Node, Vec2)>) {
        let id = self.imp().layer.borrow_mut().next_node();
        let parts = self.link_parts(page, from, start, at, next.as_ref(), id);
        self.imp().target.set(None);
        let new_node = matches!(parts.first(), Some(Content::Node(_)));
        if parts.is_empty() {
            self.queue_draw();
            return;
        }
        self.add_parts(page, parts, 0);
        if new_node {
            self.emit_by_name::<()>("label", &[&true]);
        }
    }

    /// What is being added, as it would be if the pen went up now.
    pub(super) fn linked(&self, page: usize, from: End, start: Point, at: Point, next: Option<&(Node, Vec2)>) -> Vec<Content> {
        // Only for drawing, so any id will do that no other node has.
        self.link_parts(page, from, start, at, next, NodeId(u64::MAX))
    }

    /// A line with one of its ends at another place, attached if a node is near.
    pub(super) fn attached(&self, page: usize, line: &Connector, first: bool, at: Point) -> Connector {
        let mut line = line.clone();
        let other = if first { line.to.node } else { line.from.node };
        let target = self.node_near(page, at, other);
        self.imp().target.set(target.as_ref().map(|n| self.area_of(page, n)));
        let end = target.as_ref().map_or_else(|| End::free(self.to_user(page) * at), End::on);
        *(if first { &mut line.from } else { &mut line.to }) = end;
        line
    }

    fn area_of(&self, page: usize, node: &Node) -> Rect {
        self.to_user(page).inverse().transform_rect_bbox(kurbo::Shape::bounding_box(&node.outline()))
    }

    fn nodes(&self, page: usize) -> HashMap<NodeId, Node> {
        let layer = self.imp().layer.borrow();
        let node = |a: &Annotation| if let Content::Node(n) = &a.content { Some((n.id, n.clone())) } else { None };
        layer.on_page(page).filter_map(node).collect()
    }

    /// The selected things after a change, with the lines that follow them.
    pub(super) fn preview(&self, change: impl Fn(&Content) -> Content) -> Vec<Content> {
        let Some(page) = self.imp().selection.borrow().as_ref().map(|s| s.page) else { return vec![] };
        let mut nodes = self.nodes(page);
        let mut parts: Vec<Content> = self.selected().iter().map(change).collect();
        for part in &parts {
            if let Content::Node(n) = part {
                nodes.insert(n.id, n.clone());
            }
        }
        let layer = self.imp().layer.borrow();
        let selected = self.imp().selection.borrow().as_ref().map_or_else(Vec::new, |s| s.ids.clone());
        let following = layer.attached(&selected).into_iter().filter(|id| !selected.contains(id));
        parts.extend(following.filter_map(|id| Some(layer.get(id)?.content.clone())));
        for part in &mut parts {
            if let Content::Connector(line) = part {
                line.settle(|id| nodes.get(&id));
            }
        }
        parts
    }

    /// Moves a little further so that the selected nodes are in line with
    /// others, and shows where.
    pub(super) fn lined_up(&self, by: Vec2) -> Vec2 {
        let imp = self.imp();
        imp.guides.borrow_mut().clear();
        let Some(page) = imp.selection.borrow().as_ref().map(|s| s.page) else { return by };
        let there = page_to_area(&self.pdf().pages()[page], self.layout().pages[page]);
        let area = |n: &Node| there.transform_rect_bbox(kurbo::Shape::bounding_box(&n.outline()));
        let selected: Vec<Node> =
            self.selected().into_iter().filter_map(|c| if let Content::Node(n) = c { Some(n) } else { None }).collect();
        let Some(own) = selected.iter().map(area).reduce(|a, b| a.union(b)) else { return by };
        let others: Vec<Rect> = self.nodes(page).values().filter(|n| !selected.iter().any(|s| s.id == n.id)).map(area).collect();
        let places = |r: Rect| [[r.x0, r.center().x, r.x1], [r.y0, r.center().y, r.y1]];
        // Middle with middle, and edges with edges.
        const PAIRS: [(usize, usize); 5] = [(0, 0), (0, 2), (1, 1), (2, 0), (2, 2)];
        let mut best: [Option<(f64, Rect)>; 2] = [None, None];
        for other in &others {
            for (axis, best) in best.iter_mut().enumerate() {
                for (a, b) in PAIRS {
                    let off = places(*other)[axis][b] - places(own + by)[axis][a];
                    if off.abs() < NEAR && best.is_none_or(|(least, _)| off.abs() < least.abs()) {
                        *best = Some((off, *other));
                    }
                }
            }
        }
        let by = by + Vec2::new(best[0].map_or(0.0, |b| b.0), best[1].map_or(0.0, |b| b.0));
        let own = own + by;
        for (axis, other) in best.iter().enumerate().filter_map(|(axis, best)| Some((axis, best.as_ref()?.1))) {
            let both = own.union(other);
            for (a, b) in PAIRS {
                let at = places(own)[axis][a];
                if (places(other)[axis][b] - at).abs() < 0.01 {
                    let line = if axis == 0 { Line::new((at, both.y0), (at, both.y1)) } else { Line::new((both.x0, at), (both.x1, at)) };
                    imp.guides.borrow_mut().push(line);
                }
            }
        }
        by
    }

    /// Lights up the node that a line would attach to.
    pub(super) fn draw_target(&self, snapshot: &gtk::Snapshot) {
        let Some(area) = self.imp().target.get() else { return };
        let area = area.inflate(5.0, 5.0);
        let cr = snapshot.append_cairo(&to_graphene(area.inflate(4.0, 4.0)));
        cr.rectangle(area.x0, area.y0, area.width(), area.height());
        cr.set_source_rgba(0.21, 0.52, 0.89, 0.18);
        let _ = cr.fill_preserve();
        cr.set_source_rgb(0.21, 0.52, 0.89);
        cr.set_line_width(3.0);
        cr.set_line_join(gtk::cairo::LineJoin::Round);
        let _ = cr.stroke();
    }

    pub(super) fn draw_guides(&self, snapshot: &gtk::Snapshot, idle: bool) {
        for line in self.imp().guides.borrow().iter() {
            let cr = snapshot.append_cairo(&to_graphene(Rect::from_points(line.p0, line.p1).inflate(2.0, 2.0)));
            cr.set_source_rgb(0.9, 0.2, 0.5);
            cr.set_line_width(1.0);
            cr.move_to(line.p0.x, line.p0.y);
            cr.line_to(line.p1.x, line.p1.y);
            let _ = cr.stroke();
        }
        if !idle {
            return;
        }
        for (at, out) in self.arrows() {
            let cr = snapshot.append_cairo(&to_graphene(Rect::from_center_size(at, (2.0 * ARROW + 4.0, 2.0 * ARROW + 4.0))));
            cr.arc(at.x, at.y, ARROW, 0.0, std::f64::consts::TAU);
            cr.set_source_rgba(0.21, 0.52, 0.89, 0.9);
            let _ = cr.fill();
            // An arrowhead that points away from the node.
            let (out, side) = (Vec2::new(out.x, -out.y), Vec2::new(out.y, out.x));
            for (i, p) in [at + out * 5.0, at - out * 3.0 + side * 4.5, at - out * 3.0 - side * 4.5].iter().enumerate() {
                if i == 0 { cr.move_to(p.x, p.y) } else { cr.line_to(p.x, p.y) }
            }
            cr.set_source_rgb(1.0, 1.0, 1.0);
            let _ = cr.fill();
        }
    }

    pub fn insert_template(&self, kind: Template) {
        let (page, tools) = (self.current_page(), self.tools());
        let middle = self.view().intersect(self.layout().pages[page]).center();
        let style = tools.diagram_style();
        let (nodes, lines) = template(kind, self.to_user(page) * middle, self.turn(page), 1, style.color, tools.text_size.get());
        let nodes = nodes.into_iter().map(|n| Content::Node(Node { fill: tools.fill.get(), width: style.width, ..n }));
        let lines = lines.into_iter().map(|l| Content::Connector(Connector { width: style.width, ..l }));
        let parts = nodes.chain(lines).map(text::refresh).collect();
        let ids = {
            let mut layer = self.imp().layer.borrow_mut();
            let parts = layer.as_copies(parts);
            layer.start_group();
            let ids = layer.add_all(page, parts);
            layer.settle(page);
            layer.end_group();
            ids
        };
        self.edited(page);
        self.select(page, ids);
    }

    pub fn has_parts(&self) -> bool {
        self.selected().iter().any(|c| matches!(c, Content::Node(_) | Content::Connector(_)))
    }

    /// The text of the one thing that is selected, and where that is.
    pub fn label_text(&self) -> Option<(String, Rect)> {
        let label = match self.selected().as_slice() {
            [Content::Node(n)] => n.label.clone(),
            [Content::Connector(c)] => c.label.clone(),
            _ => return None,
        };
        Some((label.map_or_else(String::new, |l| l.text), self.selected_area()?))
    }

    /// Everything that is typed until `finish_label` is one step for undo.
    pub fn start_label(&self) {
        self.imp().labelling.set(true);
        self.imp().layer.borrow_mut().start_group();
    }

    pub fn set_label(&self, new: &str) {
        let size = self.tools().text_size.get();
        self.change_selected(|c| {
            Some(match c {
                Content::Node(n) => Content::Node(text::write(n.clone(), new, n.label.as_ref().map_or(size, |l| l.size))),
                Content::Connector(c) => {
                    let size = c.label.as_ref().map_or(size, |l| l.size);
                    Content::Connector(Connector { label: text::label(new, size), ..c.clone() })
                }
                other => other.clone(),
            })
        });
    }

    pub fn finish_label(&self) {
        if !self.imp().labelling.replace(false) {
            return;
        }
        // A text box without text can't be seen, and so not be found again.
        if matches!(self.selected().as_slice(), [Content::Node(n)] if n.shape == NodeShape::Text && n.label.is_none()) {
            self.change_selected(|_| None);
            self.clear_selection();
        }
        self.imp().layer.borrow_mut().end_group();
    }
}
