//! Boxes with text, and lines that stay attached to them.

use crate::{Color, Paint};
use kurbo::{Affine, BezPath, Circle, Ellipse, Line, ParamCurve, Point, Rect, RoundedRect, Shape as _, Size, Vec2};

/// Text with its drawing. This crate has no fonts, so whoever sets the text
/// also makes the path: centred on the origin, with y pointing up.
#[derive(Clone, Debug, PartialEq)]
pub struct Label {
    pub text: String,
    /// Height of the letters in points.
    pub size: f64,
    pub path: BezPath,
}

/// Identifies a node within its document, also in saved files.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NodeId(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeShape {
    Process,
    Rounded,
    Decision,
    Terminator,
    Data,
    Database,
    Document,
    Ellipse,
    Hexagon,
    Note,
    Cloud,
    Person,
    /// Only text.
    Text,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fill {
    None,
    /// A pale tint of the line's colour.
    Light,
    Solid,
}

impl Fill {
    pub const ALL: [Fill; 3] = [Fill::None, Fill::Light, Fill::Solid];

    /// The name in files and settings. Never change one.
    pub fn id(self) -> &'static str {
        match self {
            Fill::None => "none",
            Fill::Light => "light",
            Fill::Solid => "solid",
        }
    }

    pub fn from_id(id: &str) -> Option<Fill> {
        Fill::ALL.into_iter().find(|v| v.id() == id)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub id: NodeId,
    pub shape: NodeShape,
    pub center: Point,
    pub size: Size,
    /// How far the node is turned, counterclockwise. Pages can be shown turned,
    /// and text should be upright on them.
    pub turn: f64,
    pub color: Color,
    pub width: f64,
    pub fill: Fill,
    pub label: Option<Label>,
}

impl NodeShape {
    pub const ALL: [NodeShape; 13] = [
        NodeShape::Process,
        NodeShape::Rounded,
        NodeShape::Decision,
        NodeShape::Terminator,
        NodeShape::Data,
        NodeShape::Database,
        NodeShape::Document,
        NodeShape::Ellipse,
        NodeShape::Hexagon,
        NodeShape::Note,
        NodeShape::Cloud,
        NodeShape::Person,
        NodeShape::Text,
    ];

    /// The name in files and settings. Never change one.
    pub fn id(self) -> &'static str {
        match self {
            NodeShape::Process => "process",
            NodeShape::Rounded => "rounded",
            NodeShape::Decision => "decision",
            NodeShape::Terminator => "terminator",
            NodeShape::Data => "data",
            NodeShape::Database => "database",
            NodeShape::Document => "document",
            NodeShape::Ellipse => "ellipse",
            NodeShape::Hexagon => "hexagon",
            NodeShape::Note => "note",
            NodeShape::Cloud => "cloud",
            NodeShape::Person => "person",
            NodeShape::Text => "text",
        }
    }

    pub fn from_id(id: &str) -> Option<NodeShape> {
        NodeShape::ALL.into_iter().find(|s| s.id() == id)
    }

    /// The size of a node that was tapped and not dragged.
    pub fn usual_size(self) -> Size {
        match self {
            NodeShape::Decision => Size::new(120.0, 74.0),
            NodeShape::Terminator => Size::new(110.0, 40.0),
            NodeShape::Database => Size::new(90.0, 66.0),
            NodeShape::Ellipse => Size::new(100.0, 64.0),
            NodeShape::Cloud => Size::new(120.0, 76.0),
            NodeShape::Person => Size::new(36.0, 66.0),
            NodeShape::Text => Size::new(100.0, 22.0),
            _ => Size::new(110.0, 52.0),
        }
    }

    /// How much of the width and height text can use.
    pub fn text_share(self) -> Size {
        match self {
            NodeShape::Decision => Size::new(0.62, 0.52),
            NodeShape::Ellipse | NodeShape::Cloud => Size::new(0.72, 0.62),
            NodeShape::Data | NodeShape::Hexagon => Size::new(0.7, 0.9),
            NodeShape::Database => Size::new(0.9, 0.6),
            NodeShape::Document => Size::new(0.92, 0.75),
            NodeShape::Text => Size::new(1.0, 1.0),
            _ => Size::new(0.9, 0.9),
        }
    }

    /// The outline, and lines within it. Around the origin, with y pointing up.
    fn paths(self, size: Size) -> (BezPath, Option<BezPath>) {
        let area = Rect::from_center_size(Point::ORIGIN, size);
        let (w, h) = (size.width / 2.0, size.height / 2.0);
        let polygon = |points: &[(f64, f64)]| {
            let mut path = BezPath::new();
            for (i, p) in points.iter().enumerate() {
                if i == 0 { path.move_to(*p) } else { path.line_to(*p) }
            }
            path.close_path();
            path
        };
        const EXACT: f64 = 0.01;
        match self {
            NodeShape::Process | NodeShape::Text => (area.to_path(EXACT), None),
            NodeShape::Rounded => (RoundedRect::from_rect(area, w.min(h) * 0.35).to_path(EXACT), None),
            NodeShape::Terminator => (RoundedRect::from_rect(area, w.min(h)).to_path(EXACT), None),
            NodeShape::Decision => (polygon(&[(0.0, h), (w, 0.0), (0.0, -h), (-w, 0.0)]), None),
            NodeShape::Data => {
                let slant = self.slant(size);
                (polygon(&[(-w + slant, h), (w, h), (w - slant, -h), (-w, -h)]), None)
            }
            NodeShape::Hexagon => {
                let cut = (h * 0.8).min(w * 0.5);
                (polygon(&[(-w + cut, h), (w - cut, h), (w, 0.0), (w - cut, -h), (-w + cut, -h), (-w, 0.0)]), None)
            }
            NodeShape::Ellipse => (Ellipse::from_rect(area).to_path(EXACT), None),
            NodeShape::Database => {
                // How far a curve has to pull to look like half an ellipse.
                let (lid, pull) = ((h * 0.3).min(w * 0.4), 4.0 / 3.0);
                let top = h - lid;
                let mut path = BezPath::new();
                path.move_to((-w, top));
                path.curve_to((-w, top + lid * pull), (w, top + lid * pull), (w, top));
                path.line_to((w, -top));
                path.curve_to((w, -top - lid * pull), (-w, -top - lid * pull), (-w, -top));
                path.close_path();
                let mut front = BezPath::new();
                front.move_to((-w, top));
                front.curve_to((-w, top - lid * pull), (w, top - lid * pull), (w, top));
                (path, Some(front))
            }
            NodeShape::Document => {
                let wave = (h * 0.28).min(w * 0.4);
                let mut path = BezPath::new();
                path.move_to((-w, h));
                path.line_to((w, h));
                path.line_to((w, -h + wave));
                path.curve_to((w * 0.35, -h + 2.6 * wave), (-w * 0.35, -h - 1.6 * wave), (-w, -h + wave * 0.6));
                path.close_path();
                (path, None)
            }
            NodeShape::Note => {
                let fold = (w.min(h) * 0.45).min(14.0);
                let mut corner = BezPath::new();
                corner.move_to((w - fold, h));
                corner.line_to((w - fold, h - fold));
                corner.line_to((w, h - fold));
                (polygon(&[(-w, h), (w - fold, h), (w, h - fold), (w, -h), (-w, -h)]), Some(corner))
            }
            NodeShape::Cloud => {
                // Bumps between points on an ellipse.
                let at = |i: usize, reach: f64| {
                    let angle = std::f64::consts::TAU * i as f64 / 7.0 + 0.5;
                    Point::new(w * reach * angle.cos(), h * reach * angle.sin())
                };
                let mut path = BezPath::new();
                path.move_to(at(0, 0.76));
                for i in 0..7 {
                    let (a, b) = (at(i, 0.76), at(i + 1, 0.76));
                    let out = a.midpoint(b).to_vec2() * 0.62;
                    path.curve_to(a + out, b + out, b);
                }
                path.close_path();
                (path, None)
            }
            NodeShape::Person => {
                let head = (h * 0.32).min(w * 0.8);
                let neck = h - 2.0 * head;
                let hip = -h * 0.35;
                let mut body = BezPath::new();
                for (from, to) in [
                    ((0.0, neck), (0.0, hip)),
                    ((-w, neck * 0.55), (w, neck * 0.55)),
                    ((0.0, hip), (-w * 0.8, -h)),
                    ((0.0, hip), (w * 0.8, -h)),
                ] {
                    body.move_to(from);
                    body.line_to(to);
                }
                (Circle::new((0.0, h - head), head).to_path(EXACT), Some(body))
            }
        }
    }

    fn slant(self, size: Size) -> f64 {
        if self == NodeShape::Data { (size.height * 0.4).min(size.width * 0.3) } else { 0.0 }
    }
}

impl Node {
    fn upright(&self) -> Affine {
        Affine::translate(self.center.to_vec2()) * Affine::rotate(self.turn)
    }

    /// The outline on the page.
    pub fn outline(&self) -> BezPath {
        self.upright() * self.shape.paths(self.size).0
    }

    /// Whether a point is within the node, with some room around it.
    pub fn contains(&self, point: Point, room: f64) -> bool {
        let p = self.upright().inverse() * point;
        p.x.abs() <= self.size.width / 2.0 + room && p.y.abs() <= self.size.height / 2.0 + room
    }

    pub fn paints(&self) -> Vec<Paint> {
        let (outline, inner) = self.shape.paths(self.size);
        let mut paints = Vec::new();
        let there = self.upright();
        if self.shape != NodeShape::Text {
            let fill = match self.fill {
                Fill::None => None,
                Fill::Light => Some(blend(self.color, 255, 0.15)),
                Fill::Solid => Some(self.color),
            };
            if let Some(color) = fill {
                paints.push(Paint::fill(there * outline.clone(), color));
            }
            paints.push(Paint::line(there * outline, self.width, self.color));
            if let Some(inner) = inner {
                let color = if self.fill == Fill::Solid && self.shape != NodeShape::Person { self.ink_on_fill() } else { self.color };
                paints.push(Paint::line(there * inner, self.width, color));
            }
        }
        if let Some(label) = &self.label {
            // Below the figure, or in the middle of the box.
            let down = match self.shape {
                NodeShape::Person => self.size.height / 2.0 + label.path.bounding_box().height() / 2.0 + 4.0,
                NodeShape::Database => self.size.height * 0.08,
                NodeShape::Document => -self.size.height * 0.06,
                _ => 0.0,
            };
            // Text beside or without a box has to be clear on any paper.
            let on_paper = matches!(self.shape, NodeShape::Person | NodeShape::Text) || self.fill == Fill::None;
            let color = match self.fill {
                _ if on_paper => self.color,
                Fill::Solid => self.ink_on_fill(),
                _ => blend(self.color, 0, 0.8),
            };
            paints.push(Paint::fill(there * Affine::translate((0.0, -down)) * label.path.clone(), color));
        }
        paints
    }

    fn ink_on_fill(&self) -> Color {
        let Color { r, g, b } = self.color;
        let light = 0.3 * f64::from(r) + 0.59 * f64::from(g) + 0.11 * f64::from(b) > 150.0;
        if light { blend(self.color, 0, 0.25) } else { Color { r: 255, g: 255, b: 255 } }
    }

    /// The middle of the side that faces a point, and the way out from there.
    pub fn side_facing(&self, point: Point) -> (Point, Vec2) {
        let p = Affine::rotate(-self.turn) * (point - self.center).to_point();
        let (w, h) = (self.size.width / 2.0, self.size.height / 2.0);
        let out = if (p.x / w).abs() > (p.y / h).abs() { Vec2::new(1f64.copysign(p.x), 0.0) } else { Vec2::new(0.0, 1f64.copysign(p.y)) };
        self.side(out)
    }

    /// The middle of a side, which is given by the way out when upright.
    pub fn side(&self, out: Vec2) -> (Point, Vec2) {
        let inset = self.shape.slant(self.size) / 2.0;
        let at = Point::new(out.x * (self.size.width / 2.0 - inset), out.y * self.size.height / 2.0);
        (self.upright() * at, (Affine::rotate(self.turn) * out.to_point()).to_vec2())
    }

    /// Where a straight line from the middle to a point leaves the outline.
    fn edge_towards(&self, point: Point) -> Point {
        let away = point - self.center;
        if away.hypot() < 1e-6 {
            return self.center;
        }
        let ray = Line::new(self.center, self.center + away.normalize() * (self.size.width + self.size.height));
        let outline = if self.shape == NodeShape::Person { self.upright() * NodeShape::Process.paths(self.size).0 } else { self.outline() };
        let hits = outline.segments().flat_map(|s| s.intersect_line(ray).into_iter().map(|hit| hit.line_t).collect::<Vec<_>>());
        ray.eval(hits.fold(0.0, f64::max))
    }
}

/// Mixes with black (0) or white (255), keeping `share` of the colour.
fn blend(c: Color, with: u8, share: f64) -> Color {
    let part = |c: u8| (f64::from(c) * share + f64::from(with) * (1.0 - share)).round() as u8;
    Color { r: part(c.r), g: part(c.g), b: part(c.b) }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    Straight,
    /// Only level and upright, with corners.
    Elbow,
    Curved,
}

impl Route {
    pub const ALL: [Route; 3] = [Route::Straight, Route::Elbow, Route::Curved];

    /// The name in files and settings. Never change one.
    pub fn id(self) -> &'static str {
        match self {
            Route::Straight => "straight",
            Route::Elbow => "elbow",
            Route::Curved => "curved",
        }
    }

    pub fn from_id(id: &str) -> Option<Route> {
        Route::ALL.into_iter().find(|v| v.id() == id)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tips {
    None,
    End,
    Both,
}

impl Tips {
    pub const ALL: [Tips; 3] = [Tips::None, Tips::End, Tips::Both];

    /// The name in files and settings. Never change one.
    pub fn id(self) -> &'static str {
        match self {
            Tips::None => "none",
            Tips::End => "end",
            Tips::Both => "both",
        }
    }

    pub fn from_id(id: &str) -> Option<Tips> {
        Tips::ALL.into_iter().find(|v| v.id() == id)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct End {
    pub at: Point,
    /// The way the line leaves from here.
    pub out: Vec2,
    pub node: Option<NodeId>,
}

impl End {
    pub fn free(at: Point) -> Self {
        Self { at, out: Vec2::ZERO, node: None }
    }

    pub fn on(node: &Node) -> Self {
        Self { at: node.center, out: Vec2::ZERO, node: Some(node.id) }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Connector {
    pub from: End,
    pub to: End,
    pub route: Route,
    pub tips: Tips,
    pub dashed: bool,
    pub color: Color,
    pub width: f64,
    pub turn: f64,
    pub label: Option<Label>,
}

impl Connector {
    /// Finds the places where the line meets its nodes. An end without a node,
    /// or whose node is gone, stays where it is.
    pub fn settle<'a>(&mut self, node: impl Fn(NodeId) -> Option<&'a Node>) {
        let nodes = [self.from, self.to].map(|end| end.node.and_then(&node));
        let middle = [nodes[0].map_or(self.from.at, |n| n.center), nodes[1].map_or(self.to.at, |n| n.center)];
        for (end, node, other) in [(&mut self.from, nodes[0], middle[1]), (&mut self.to, nodes[1], middle[0])] {
            let away = other - end.at;
            (end.at, end.out) = match node {
                Some(n) if self.route == Route::Straight => (n.edge_towards(other), Vec2::ZERO),
                Some(n) => n.side_facing(other),
                None => {
                    let away = Affine::rotate(-self.turn) * away.to_point();
                    let out = if away.x.abs() > away.y.abs() {
                        Vec2::new(1f64.copysign(away.x), 0.0)
                    } else {
                        Vec2::new(0.0, 1f64.copysign(away.y))
                    };
                    (end.at, (Affine::rotate(self.turn) * out.to_point()).to_vec2())
                }
            };
        }
    }

    /// The corners of the line, without curves.
    fn corners(&self) -> Vec<Point> {
        let (a, b) = (self.from.at, self.to.at);
        if self.route != Route::Elbow {
            return vec![a, b];
        }
        // Upright, so that level and upright are along the axes.
        let (there, back) = (Affine::rotate(-self.turn), Affine::rotate(self.turn));
        let (p, q) = (there * a, there * b);
        let level = |out: Vec2| {
            let v = there * out.to_point();
            v.x.abs() > v.y.abs()
        };
        let bends = match (level(self.from.out), level(self.to.out)) {
            (true, true) => {
                let x = (p.x + q.x) / 2.0;
                vec![Point::new(x, p.y), Point::new(x, q.y)]
            }
            (false, false) => {
                let y = (p.y + q.y) / 2.0;
                vec![Point::new(p.x, y), Point::new(q.x, y)]
            }
            (true, false) => vec![Point::new(q.x, p.y)],
            (false, true) => vec![Point::new(p.x, q.y)],
        };
        let mut corners = vec![a];
        corners.extend(bends.into_iter().map(|c| back * c));
        corners.push(b);
        corners.dedup_by(|a, b| a.distance(*b) < 0.01);
        if corners.len() < 2 { vec![a, b] } else { corners }
    }

    /// The line itself, and the directions in which it arrives at each end.
    fn line(&self) -> (BezPath, [Vec2; 2]) {
        let corners = self.corners();
        let (a, b) = (corners[0], corners[corners.len() - 1]);
        let direction = |v: Vec2| if v.hypot() > 1e-9 { v.normalize() } else { Vec2::new(1.0, 0.0) };
        let mut path = BezPath::new();
        path.move_to(a);
        if self.route == Route::Curved {
            let reach = a.distance(b) * 0.5;
            path.curve_to(a + self.from.out * reach, b + self.to.out * reach, b);
            return (path, [direction(-self.from.out), direction(-self.to.out)]);
        }
        corners[1..].iter().for_each(|c| path.line_to(*c));
        (path, [direction(a - corners[1]), direction(b - corners[corners.len() - 2])])
    }

    /// Where to put text, and the way along the line there.
    fn middle(&self) -> (Point, Vec2) {
        let (path, _) = self.line();
        let segments: Vec<_> = path.segments().collect();
        let longest = segments.iter().max_by(|a, b| length(a).total_cmp(&length(b)));
        longest.map_or((self.from.at, Vec2::new(1.0, 0.0)), |s| (s.eval(0.5), s.eval(0.6) - s.eval(0.4)))
    }

    pub fn paints(&self) -> Vec<Paint> {
        let (path, arrive) = self.line();
        let length = 5.0 + 3.0 * self.width;
        let mut paints = vec![Paint { pen: Some((self.width, self.dashed)), ..Paint::line(path, self.width, self.color) }];
        let tip = |at: Point, along: Vec2| {
            let (back, side) = (at - along * length, along.turn_90() * length * 0.42);
            let mut tip = BezPath::new();
            tip.move_to(at);
            tip.line_to(back + side);
            tip.line_to(back - side);
            tip.close_path();
            Paint::fill(tip, self.color)
        };
        if self.tips != Tips::None {
            paints.push(tip(self.to.at, arrive[1]));
        }
        if self.tips == Tips::Both {
            paints.push(tip(self.from.at, arrive[0]));
        }
        if let Some(label) = &self.label {
            let (at, along) = self.middle();
            let upright = Affine::rotate(-self.turn) * along.to_point();
            let size = label.path.bounding_box().size();
            // Above a level line, and to the right of an upright one.
            let beside = if upright.x.abs() > upright.y.abs() {
                Vec2::new(0.0, size.height / 2.0 + 4.0)
            } else {
                Vec2::new(size.width / 2.0 + 5.0, 0.0)
            };
            let place = Affine::translate(at.to_vec2()) * Affine::rotate(self.turn) * Affine::translate(beside);
            paints.push(Paint::fill(place * label.path.clone(), self.color));
        }
        paints
    }

    /// Whether a circle around `center` touches the line or its text.
    pub fn touches(&self, center: Point, radius: f64) -> bool {
        use kurbo::ParamCurveNearest;
        let near = self.line().0.segments().any(|s| s.nearest(center, 0.01).distance_sq <= (radius + self.width / 2.0).powi(2));
        near || self.label.is_some() && self.paints().last().is_some_and(|p| p.path.bounding_box().inflate(radius, radius).contains(center))
    }
}

fn length(segment: &kurbo::PathSeg) -> f64 {
    use kurbo::ParamCurveArclen;
    segment.arclen(0.1)
}

/// Diagrams to start from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Template {
    Flowchart,
    MindMap,
    OrgChart,
    Timeline,
}

/// A template around a point, with ids counted from `first`. The labels still
/// need their paths.
pub fn template(kind: Template, middle: Point, turn: f64, first: u64, color: Color, size: f64) -> (Vec<Node>, Vec<Connector>) {
    use NodeShape::{Decision, Ellipse, Process, Rounded, Terminator, Text};
    type Box = (NodeShape, &'static str, f64, f64);
    type Edge = (usize, usize, &'static str);
    let (boxes, edges, route, tips): (Vec<Box>, Vec<Edge>, Route, Tips) = match kind {
        Template::Flowchart => (
            vec![
                (Terminator, "Start", 0., 170.),
                (Process, "Do something", 0., 90.),
                (Decision, "Did it work?", 0., -5.),
                (Terminator, "End", 0., -105.),
                (Process, "Try again", 160., -5.),
            ],
            vec![(0, 1, ""), (1, 2, ""), (2, 3, "Yes"), (2, 4, "No"), (4, 1, "")],
            Route::Elbow,
            Tips::End,
        ),
        Template::MindMap => (
            vec![
                (Ellipse, "Topic", 0., 0.),
                (Rounded, "Idea 1", 165., 75.),
                (Rounded, "Idea 2", 165., -75.),
                (Rounded, "Idea 3", -165., 75.),
                (Rounded, "Idea 4", -165., -75.),
            ],
            vec![(0, 1, ""), (0, 2, ""), (0, 3, ""), (0, 4, "")],
            Route::Curved,
            Tips::None,
        ),
        Template::OrgChart => (
            vec![
                (Rounded, "Lead", 0., 90.),
                (Rounded, "Team A", -140., 0.),
                (Rounded, "Team B", 0., 0.),
                (Rounded, "Team C", 140., 0.),
                (Rounded, "Person", -140., -90.),
                (Rounded, "Person", 140., -90.),
            ],
            vec![(0, 1, ""), (0, 2, ""), (0, 3, ""), (1, 4, ""), (3, 5, "")],
            Route::Elbow,
            Tips::None,
        ),
        Template::Timeline => (
            vec![
                (Ellipse, "1", -165., 0.),
                (Ellipse, "2", -55., 0.),
                (Ellipse, "3", 55., 0.),
                (Ellipse, "4", 165., 0.),
                (Text, "First step", -165., -36.),
                (Text, "Second step", -55., -36.),
                (Text, "Third step", 55., -36.),
                (Text, "Last step", 165., -36.),
            ],
            vec![(0, 1, ""), (1, 2, ""), (2, 3, "")],
            Route::Straight,
            Tips::End,
        ),
    };
    let label = |text: &str| (!text.is_empty()).then(|| Label { text: text.into(), size, path: BezPath::new() });
    let there = Affine::translate(middle.to_vec2()) * Affine::rotate(turn);
    let nodes: Vec<Node> = boxes
        .into_iter()
        .zip(first..)
        .map(|((shape, text, x, y), id)| {
            let usual = if kind == Template::Timeline && shape == Ellipse { Size::new(36.0, 36.0) } else { shape.usual_size() };
            Node {
                id: NodeId(id),
                shape,
                center: there * Point::new(x, y),
                size: usual,
                turn,
                color,
                width: 1.25,
                fill: Fill::Light,
                label: label(text),
            }
        })
        .collect();
    let connectors = edges.into_iter().map(|(from, to, text)| {
        let mut c = Connector {
            from: End::on(&nodes[from]),
            to: End::on(&nodes[to]),
            route,
            tips,
            dashed: false,
            color,
            width: 1.25,
            turn,
            label: label(text),
        };
        c.settle(|id| nodes.iter().find(|n| n.id == id));
        c
    });
    let connectors = connectors.collect();
    (nodes, connectors)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::FRAC_PI_2;

    const BLUE: Color = Color { r: 30, g: 80, b: 200 };

    fn node(id: u64, shape: NodeShape, x: f64, y: f64) -> Node {
        Node {
            id: NodeId(id),
            shape,
            center: Point::new(x, y),
            size: Size::new(100., 50.),
            turn: 0.0,
            color: BLUE,
            width: 1.0,
            fill: Fill::Light,
            label: None,
        }
    }
    fn connect(a: &Node, b: &Node, route: Route) -> Connector {
        let mut c = Connector {
            from: End::on(a),
            to: End::on(b),
            route,
            tips: Tips::End,
            dashed: false,
            color: BLUE,
            width: 1.0,
            turn: 0.0,
            label: None,
        };
        c.settle(|id| [a, b].into_iter().find(|n| n.id == id));
        c
    }

    #[test]
    fn shapes_stay_within_their_size() {
        for shape in NodeShape::ALL {
            assert_eq!(NodeShape::from_id(shape.id()), Some(shape));
            for size in [Size::new(100., 50.), Size::new(20., 200.), Size::new(300., 12.)] {
                let n = Node { size, ..node(1, shape, 0., 0.) };
                let b = n.outline().bounding_box();
                assert!(b.width() <= size.width + 0.1 && b.height() <= size.height * 1.02 + 0.1, "{shape:?} {size:?}: {b:?}");
                assert!(n.contains(Point::new(size.width / 2. - 1., 0.), 0.0) && !n.contains(Point::new(size.width / 2. + 2., 0.), 1.0));
            }
        }
    }

    #[test]
    fn lines_leave_from_the_side_that_faces_the_other_node() {
        let a = node(1, NodeShape::Process, 0., 0.);
        for (x, y, at) in [(300., 10., (50., 0.)), (-300., 0., (-50., 0.)), (5., 200., (0., 25.)), (0., -200., (0., -25.))] {
            let c = connect(&a, &node(2, NodeShape::Decision, x, y), Route::Elbow);
            assert!(c.from.at.distance(at.into()) < 1e-6, "{:?}", c.from.at);
            assert!(c.from.out.dot(c.to.out) < -0.99, "they face each other");
            // Only level and upright pieces.
            assert!(c.corners().windows(2).all(|w| (w[0].x - w[1].x).abs() < 1e-6 || (w[0].y - w[1].y).abs() < 1e-6));
        }
    }

    #[test]
    fn straight_lines_end_on_the_outline() {
        for shape in NodeShape::ALL {
            let (a, b) = (node(1, shape, 0., 0.), node(2, shape, 300., 170.));
            let c = connect(&a, &b, Route::Straight);
            let along = (b.center - a.center).normalize();
            assert!((c.from.at - a.center).cross(along).abs() < 1e-6, "{shape:?}: aims at the other one");
            let away = c.from.at.distance(a.center);
            assert!(away > 8.0 && away < 56.0, "{shape:?}: {away}");
        }
    }

    #[test]
    fn moving_a_node_takes_the_line_along_and_a_missing_one_does_not() {
        let (a, mut b) = (node(1, NodeShape::Process, 0., 0.), node(2, NodeShape::Process, 300., 0.));
        let mut c = connect(&a, &b, Route::Elbow);
        b.center = Point::new(0., 300.);
        c.settle(|id| [&a, &b].into_iter().find(|n| n.id == id));
        assert_eq!((c.from.at, c.to.at), (Point::new(0., 25.), Point::new(0., 275.)));
        c.settle(|id| (id == a.id).then_some(&a));
        assert_eq!(c.to.at, Point::new(0., 275.));
    }

    #[test]
    fn turned_nodes_have_turned_sides() {
        let n = Node { turn: FRAC_PI_2, ..node(1, NodeShape::Process, 0., 0.) };
        let b = n.outline().bounding_box();
        assert!((b.width() - 50.).abs() < 1e-6 && (b.height() - 100.).abs() < 1e-6);
        let (at, out) = n.side(Vec2::new(1.0, 0.0));
        assert!(at.distance(Point::new(0., 50.)) < 1e-6 && (out - Vec2::new(0.0, 1.0)).hypot() < 1e-6);
    }

    #[test]
    fn templates_are_connected_and_do_not_overlap() {
        for kind in [Template::Flowchart, Template::MindMap, Template::OrgChart, Template::Timeline] {
            let (nodes, connectors) = template(kind, Point::new(300., 400.), 0.0, 10, BLUE, 11.0);
            assert!(nodes.iter().all(|n| n.id.0 >= 10) && !connectors.is_empty());
            for (i, a) in nodes.iter().enumerate() {
                for b in &nodes[i + 1..] {
                    let overlap = a.outline().bounding_box().intersect(b.outline().bounding_box());
                    assert!(overlap.width() <= 0.0 || overlap.height() <= 0.0, "{kind:?}: {:?} {:?}", a.label, b.label);
                }
            }
            for c in &connectors {
                assert!(c.from.at.distance(c.to.at) > 5.0 && c.touches(c.middle().0, 1.0));
            }
        }
    }
}
