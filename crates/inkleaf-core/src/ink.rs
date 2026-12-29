use crate::{Blend, Paint};
use kurbo::{Affine, BezPath, Circle, Line, ParamCurveNearest, Point, Rect, Shape as _, Vec2};
use std::f64::consts::FRAC_PI_4;

/// Points closer together than this add size but no visible detail.
const MIN_STEP: f64 = 0.1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Brush {
    /// Nearly even lines, for writing.
    Ballpoint,
    /// Always the same width, for drawings and diagrams.
    Technical,
    /// Soft and a little wider under pressure.
    Felt,
    /// Wider the harder you press.
    Fountain,
    /// From a hair to a broad stroke, for drawing.
    Paintbrush,
    /// A broad nib held at 45 degrees: thin up, thick down.
    Calligraphy,
    /// Lets the page shine through a little.
    Pencil,
    /// For shading. Gets darker where strokes cross.
    SoftPencil,
    /// Very thin colour that builds up in layers.
    Watercolour,
    /// Multiplies with the page, so text stays readable.
    Marker,
}

impl Brush {
    pub const ALL: [Brush; 10] = [
        Brush::Ballpoint,
        Brush::Technical,
        Brush::Felt,
        Brush::Fountain,
        Brush::Paintbrush,
        Brush::Calligraphy,
        Brush::Pencil,
        Brush::SoftPencil,
        Brush::Watercolour,
        Brush::Marker,
    ];

    /// The name in files and settings. Never change one.
    pub fn id(self) -> &'static str {
        match self {
            Brush::Ballpoint => "ballpoint",
            Brush::Technical => "technical",
            Brush::Felt => "felt",
            Brush::Fountain => "fountain",
            Brush::Paintbrush => "brush",
            Brush::Calligraphy => "calligraphy",
            Brush::Pencil => "pencil",
            Brush::SoftPencil => "soft-pencil",
            Brush::Watercolour => "watercolour",
            Brush::Marker => "marker",
        }
    }

    pub fn from_id(id: &str) -> Option<Brush> {
        Brush::ALL.into_iter().find(|b| b.id() == id)
    }

    /// Whether the width changes along a stroke.
    pub fn varies(self) -> bool {
        !matches!(self, Brush::Technical | Brush::Marker)
    }

    pub fn multiplies(self) -> bool {
        self == Brush::Marker
    }

    pub fn usual_opacity(self) -> f64 {
        match self {
            Brush::Pencil => 0.7,
            Brush::SoftPencil => 0.45,
            Brush::Watercolour => 0.25,
            _ => 1.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InkStyle {
    pub brush: Brush,
    pub color: Color,
    /// Width in points at half pressure.
    pub width: f64,
    /// From 0 to 1.
    pub opacity: f64,
}

impl InkStyle {
    pub fn new(brush: Brush, color: Color, width: f64) -> Self {
        Self { brush, color, width, opacity: brush.usual_opacity() }
    }

    /// Half pressure gives the nominal width, which is also what a mouse
    /// draws. Light strokes stay visible, because a pressure curve may never
    /// let the pen report much.
    fn width_along(&self, direction: Vec2, pressure: f64) -> f64 {
        self.width
            * match self.brush {
                Brush::Ballpoint => 0.85 + 0.3 * pressure,
                Brush::Felt => 0.75 + 0.5 * pressure,
                Brush::Pencil => 0.7 + 0.6 * pressure,
                Brush::Watercolour => 0.5 + pressure,
                Brush::SoftPencil => 0.4 + 1.2 * pressure,
                Brush::Fountain => 0.35 + 1.3 * pressure,
                Brush::Paintbrush => 0.1 + 1.8 * pressure,
                Brush::Calligraphy => {
                    let across = if direction == Vec2::ZERO { 0.7 } else { (direction.atan2() - FRAC_PI_4).sin().abs() };
                    (0.25 + 1.15 * across) * (0.7 + 0.6 * pressure)
                }
                Brush::Technical | Brush::Marker => 1.0,
            }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InkPoint {
    pub pos: Point,
    /// From 0 to 1.
    pub pressure: f64,
}

impl InkPoint {
    /// What a device without pressure reports.
    pub const NO_PRESSURE: f64 = 0.5;

    pub(crate) fn lerp(self, other: InkPoint, t: f64) -> InkPoint {
        InkPoint { pos: self.pos.lerp(other.pos, t), pressure: self.pressure + (other.pressure - self.pressure) * t }
    }
}

/// How to draw a stroke: always as one path, so that its pieces don't show
/// where they meet. The screen and the file both go by this.
pub(crate) enum Outline {
    /// Fill this path, counting overlaps once (the nonzero rule).
    Fill(BezPath),
    /// Follow this path with a round pen of this width.
    Line(BezPath, f64),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stroke {
    pub style: InkStyle,
    points: Vec<InkPoint>,
}

impl Stroke {
    pub fn new(style: InkStyle) -> Self {
        Self { style, points: Vec::new() }
    }

    pub fn push(&mut self, pos: Point, pressure: f64) {
        if !pos.is_finite() || !pressure.is_finite() {
            return;
        }
        let pressure = pressure.clamp(0.0, 1.0);
        if let Some(last) = self.points.last_mut()
            && last.pos.distance(pos) < MIN_STEP
        {
            // A dot is made by pressing down in one place.
            last.pressure = last.pressure.max(pressure);
            return;
        }
        self.points.push(InkPoint { pos, pressure });
    }

    /// Moved, scaled or mirrored, with the width scaled as well.
    pub fn transformed(&self, by: Affine) -> Stroke {
        let width = self.style.width * by.determinant().abs().sqrt();
        let points = self.points.iter().map(|p| InkPoint { pos: by * p.pos, ..*p }).collect();
        Stroke { style: InkStyle { width, ..self.style }, points }
    }

    /// Without the points that make no visible difference, since a pen sends
    /// hundreds of them each second.
    pub fn simplified(&self) -> Stroke {
        const OFF: f64 = 0.04;
        const PRESSURE: f64 = 0.02;
        let points = &self.points;
        let mut keep = vec![false; points.len()];
        let mut open = vec![(0, points.len().saturating_sub(1))];
        while let Some((from, to)) = open.pop() {
            for end in [from, to] {
                if let Some(keep) = keep.get_mut(end) {
                    *keep = true;
                }
            }
            // Of the points between, the one that is missed the most.
            let missed = |i: usize| {
                let (a, b, p) = (points[from], points[to], points[i]);
                let along = b.pos - a.pos;
                let t = if along.hypot2() > 0.0 { ((p.pos - a.pos).dot(along) / along.hypot2()).clamp(0.0, 1.0) } else { 0.0 };
                let on = a.lerp(b, t);
                (on.pos.distance(p.pos) / OFF).max((on.pressure - p.pressure).abs() / PRESSURE)
            };
            let worst = (from + 1..to).map(|i| (i, missed(i))).max_by(|a, b| a.1.total_cmp(&b.1));
            if let Some((i, _)) = worst.filter(|(_, miss)| *miss > 1.0) {
                open.extend([(from, i), (i, to)]);
            }
        }
        Stroke { style: self.style, points: points.iter().zip(keep).filter(|(_, keep)| *keep).map(|(p, _)| *p).collect() }
    }

    pub fn restyled(&self, change: impl Fn(InkStyle) -> InkStyle) -> Stroke {
        Stroke { style: change(self.style), points: self.points.clone() }
    }

    /// Between two strokes, for animations. Both are followed at the same pace.
    pub fn morph(&self, to: &Stroke, t: f64) -> Stroke {
        const STEPS: usize = 48;
        let (a, b) = (self.spread(STEPS), to.spread(STEPS));
        Stroke { style: to.style, points: a.iter().zip(&b).map(|(a, b)| a.lerp(*b, t)).collect() }
    }

    /// Points at even distances along the stroke.
    pub(crate) fn spread(&self, count: usize) -> Vec<InkPoint> {
        let Some(first) = self.points.first() else { return vec![] };
        let total: f64 = self.points.windows(2).map(|w| w[0].pos.distance(w[1].pos)).sum();
        let (mut at, mut step, mut out) = (0.0, 0, vec![*first]);
        for i in 1..count {
            let goal = total * i as f64 / (count - 1) as f64;
            while step + 2 < self.points.len() && at + self.points[step].pos.distance(self.points[step + 1].pos) < goal {
                at += self.points[step].pos.distance(self.points[step + 1].pos);
                step += 1;
            }
            let (a, b) = (self.points[step], self.points[(step + 1).min(self.points.len() - 1)]);
            let length = a.pos.distance(b.pos);
            out.push(if length > 0.0 { a.lerp(b, ((goal - at) / length).clamp(0.0, 1.0)) } else { a });
        }
        out
    }

    /// Whether most of the stroke is within a closed path.
    pub fn is_inside(&self, path: &BezPath) -> bool {
        let inside = self.points.iter().filter(|p| path.winding(p.pos) != 0).count();
        inside * 2 > self.points.len()
    }

    pub fn points(&self) -> &[InkPoint] {
        &self.points
    }

    fn piece(&self, a: InkPoint, b: InkPoint) -> (Line, f64) {
        (Line::new(a.pos, b.pos), self.style.width_along(b.pos - a.pos, (a.pressure + b.pressure) / 2.0))
    }

    /// The straight pieces of the stroke with the width of each. A dot is one
    /// piece without length, which round line caps turn into a circle.
    pub fn segments(&self) -> impl Iterator<Item = (Line, f64)> + '_ {
        let dot = match self.points.as_slice() {
            [p] => Some(self.piece(*p, *p)),
            _ => None,
        };
        dot.into_iter().chain(self.points.windows(2).map(|w| self.piece(w[0], w[1])))
    }

    /// The area the stroke covers, including its width.
    pub fn bounds(&self) -> Option<Rect> {
        if self.points.is_empty() {
            return None;
        }
        Some(match self.outline() {
            Outline::Fill(path) => path.bounding_box(),
            Outline::Line(path, width) => path.bounding_box().inflate(width / 2.0, width / 2.0),
        })
    }

    pub fn paint(&self) -> Paint {
        let style = self.style;
        let paint = match self.outline() {
            Outline::Fill(path) => Paint::fill(path, style.color),
            Outline::Line(path, width) => Paint::line(path, width, style.color),
        };
        let blend = if style.brush.multiplies() { Blend::Multiply } else { Blend::Normal };
        Paint { opacity: style.opacity, blend, ..paint }
    }

    pub(crate) fn outline(&self) -> Outline {
        if self.style.brush.varies() {
            return Outline::Fill(self.varying_outline());
        }
        let mut path = BezPath::new();
        if let Some(first) = self.points.first() {
            path.move_to(first.pos);
            // A dot is a line that goes nowhere.
            path.extend(self.points.iter().skip(self.points.len().min(2) - 1).map(|p| kurbo::PathEl::LineTo(p.pos)));
        }
        Outline::Line(path, self.style.width)
    }

    /// Strips made of a four-sided piece for each step, and circles at the ends and wherever the pieces would leave a gap. All of
    /// them turn the same way, so overlaps never cancel out.
    fn varying_outline(&self) -> BezPath {
        let mut path = BezPath::new();
        let points = &self.points;
        let steps: Vec<Vec2> = points.windows(2).map(|w| (w[1].pos - w[0].pos).normalize()).collect();
        let radius = |i: usize| {
            let around = &steps[i.saturating_sub(1)..(i + 1).min(steps.len())];
            // Opposite directions would cancel out and look like a dot.
            let sum = around.iter().fold(Vec2::ZERO, |a, b| a + *b);
            let direction = if sum.hypot() < 1e-6 { around.first().copied().unwrap_or_default() } else { sum };
            self.style.width_along(direction, points[i].pressure) / 2.0
        };
        let radii: Vec<f64> = (0..points.len()).map(radius).collect();
        let mut circles = vec![false; points.len()];
        if let (Some(first), true) = (circles.first_mut(), points.len() == 1) {
            *first = true;
        }
        // Both sides of the strip that is being made.
        let (mut left, mut right, mut joined) = (Vec::new(), Vec::new(), false);
        let close = |path: &mut BezPath, left: &mut Vec<Point>, right: &mut Vec<Point>| {
            for (i, p) in left.drain(..1.min(left.len())).chain(right.drain(..)).enumerate() {
                if i == 0 { path.move_to(p) } else { path.line_to(p) }
            }
            if !left.is_empty() {
                left.drain(..).rev().for_each(|p| path.line_to(p));
                path.close_path();
            }
        };
        for (i, along) in steps.iter().enumerate() {
            // Towards the next step at each end, if the turn is gentle.
            let side = |neighbour: Option<&Vec2>| neighbour.filter(|n| n.dot(*along) > 0.5).map(|n| (*n + *along).normalize().turn_90());
            let (from, to) = (side(i.checked_sub(1).map(|p| &steps[p])), side(steps.get(i + 1)));
            let corners = |from: Vec2, to: Vec2| {
                let ((a, b), (ra, rb)) = ((points[i].pos, points[i + 1].pos), (radii[i], radii[i + 1]));
                [a + from * ra, a - from * ra, b - to * rb, b + to * rb]
            };
            let straight = along.turn_90();
            let mut piece = corners(from.unwrap_or(straight), to.unwrap_or(straight));
            // In a tight curve the inner side can run backwards.
            let twisted = (piece[2] - piece[1]).dot(*along) <= 0.0 || (piece[3] - piece[0]).dot(*along) <= 0.0;
            if twisted {
                piece = corners(straight, straight);
            }
            circles[i] |= twisted || from.is_none();
            circles[i + 1] |= twisted || to.is_none();
            // Pieces that share a side become one, which looks the same and
            // makes for much smaller files.
            if joined && !twisted && from.is_some() {
                right.push(piece[2]);
                left.push(piece[3]);
            } else {
                close(&mut path, &mut left, &mut right);
                right.extend([piece[1], piece[2]]);
                left.extend([piece[0], piece[3]]);
            }
            joined = !twisted && to.is_some();
        }
        close(&mut path, &mut left, &mut right);
        for (i, _) in circles.iter().enumerate().filter(|(_, needed)| **needed) {
            path.extend(Circle::new(points[i].pos, radii[i]).path_elements(0.01));
        }
        path
    }

    /// Whether a circle around `center` touches the ink.
    pub fn touches(&self, center: Point, radius: f64) -> bool {
        self.segments().any(|(line, width)| {
            let reach = radius + width / 2.0;
            line.nearest(center, 1e-6).distance_sq <= reach * reach
        })
    }

    /// What is left after erasing a circle, or nothing if it doesn't touch the
    /// ink. The cut leaves room for the round ends of the pieces.
    pub fn without(&self, center: Point, radius: f64) -> Option<Vec<Stroke>> {
        if !self.touches(center, radius) {
            return None;
        }
        let mut pieces = vec![Stroke::new(self.style)];
        for w in self.points.windows(2) {
            let (a, b) = (w[0], w[1]);
            let reach = radius + self.piece(a, b).1 / 2.0;
            let last = pieces.last_mut()?;
            match inside(a.pos - center, b.pos - a.pos, reach) {
                None => {
                    last.push(a.pos, a.pressure);
                    last.push(b.pos, b.pressure);
                }
                Some((from, to)) => {
                    if from > 0.0 {
                        let end = a.lerp(b, from);
                        last.push(a.pos, a.pressure);
                        last.push(end.pos, end.pressure);
                    }
                    let mut next = Stroke::new(self.style);
                    if to < 1.0 {
                        let start = a.lerp(b, to);
                        next.push(start.pos, start.pressure);
                        next.push(b.pos, b.pressure);
                    }
                    pieces.push(next);
                }
            }
        }
        // Single points would show up as dots that nobody drew.
        pieces.retain(|p| p.points.len() > 1);
        Some(pieces)
    }
}

/// Which part of the way along `along` is within `radius` of the origin.
fn inside(start: Vec2, along: Vec2, radius: f64) -> Option<(f64, f64)> {
    let (a, b, c) = (along.hypot2(), start.dot(along), start.hypot2() - radius * radius);
    let root = b * b - a * c;
    if a == 0.0 || root <= 0.0 {
        return None;
    }
    let (from, to) = ((-b - root.sqrt()) / a, (-b + root.sqrt()) / a);
    (from < 1.0 && to > 0.0).then_some((from.max(0.0), to.min(1.0)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const HALF: f64 = InkPoint::NO_PRESSURE;

    fn stroke(brush: Brush, points: &[(f64, f64, f64)]) -> Stroke {
        let color = Color { r: 0, g: 0, b: 0 };
        let mut s = Stroke::new(InkStyle::new(brush, color, 2.0));
        for &(x, y, p) in points {
            s.push(Point::new(x, y), p);
        }
        s
    }
    fn width(brush: Brush, to: (f64, f64), pressure: f64) -> f64 {
        stroke(brush, &[(0., 0., pressure), (to.0, to.1, pressure)]).segments().next().unwrap().1
    }

    #[test]
    fn brushes_differ_in_how_they_take_pressure() {
        let range = |b| width(b, (9., 0.), 1.0) / width(b, (9., 0.), 0.0);
        assert!(range(Brush::Ballpoint) < 1.5);
        assert!(range(Brush::Fountain) > 3.0);
        assert!(range(Brush::Paintbrush) > 10.0);
        for brush in Brush::ALL {
            assert_eq!(range(brush) == 1.0, !brush.varies(), "{brush:?}");
            assert_eq!(Brush::from_id(brush.id()), Some(brush));
        }
    }

    #[test]
    fn a_mouse_draws_the_nominal_width() {
        for brush in Brush::ALL.into_iter().filter(|b| *b != Brush::Calligraphy) {
            assert!((width(brush, (5., 0.), HALF) - 2.0).abs() < 1e-9, "{brush:?}");
        }
    }

    #[test]
    fn calligraphy_is_thin_up_and_thick_down() {
        let (up, down) = (width(Brush::Calligraphy, (5., 5.), HALF), width(Brush::Calligraphy, (5., -5.), HALF));
        assert!(down > 4.0 * up);
        assert!((up - width(Brush::Calligraphy, (-5., -5.), HALF)).abs() < 1e-9, "the way back looks the same");
    }

    /// A tight spiral with changing pressure, and a zigzag at its end.
    fn scribble(brush: Brush) -> Stroke {
        let mut points: Vec<_> = (0..400)
            .map(|i| {
                let t = f64::from(i) / 12.0;
                (t.cos() * t, t.sin() * t, 0.5 + 0.5 * (t * 2.0).sin())
            })
            .collect();
        points.extend([(0., 0., 1.), (20., 3., 0.2), (0., 6., 0.9), (20., 9., 0.1), (20., 9.2, 1.0)]);
        let mut s = stroke(brush, &points);
        s.style.width = 5.0;
        s
    }

    #[test]
    fn outlines_have_no_holes() {
        for brush in Brush::ALL.into_iter().filter(|b| b.varies()) {
            for s in [scribble(brush), stroke(brush, &[(0., 0., 0.5), (30., 0., 0.5)])] {
                let Outline::Fill(path) = s.outline() else { panic!("{brush:?} has no fill") };
                for w in s.points().windows(2) {
                    let along = (w[1].pos - w[0].pos).normalize();
                    // Exactly between two pieces there is no telling, so stay
                    // next to where they meet.
                    for at in [0.01, 0.25, 0.5, 0.75, 0.99].map(|t| w[0].lerp(w[1], t)) {
                        // Calligraphy narrows in corners, so only its middle.
                        let reach = if brush == Brush::Calligraphy { 0.0 } else { 0.8 * s.style.width_along(along, at.pressure) / 2.0 };
                        for side in [-reach, 0.0, reach] {
                            let pos = at.pos + along.turn_90() * side;
                            assert!(path.winding(pos) != 0, "{brush:?} has a hole at {pos:?}");
                        }
                    }
                }
            }
            let Outline::Fill(dot) = stroke(brush, &[(0., 0., 0.5)]).outline() else { panic!() };
            assert!(dot.winding(Point::new(0.3, 0.0)) != 0);
        }
    }

    #[test]
    fn every_piece_of_an_outline_turns_the_same_way() {
        for brush in Brush::ALL.into_iter().filter(|b| b.varies()) {
            let Outline::Fill(path) = scribble(brush).outline() else { panic!() };
            let pieces: Vec<&[kurbo::PathEl]> = path.elements().split_inclusive(|e| matches!(e, kurbo::PathEl::ClosePath)).collect();
            let areas: Vec<f64> = pieces.iter().map(|p| p.area()).collect();
            assert!(areas.iter().all(|a| *a > 0.0), "{brush:?}: {:?}", areas.iter().find(|a| **a <= 0.0));
        }
    }

    #[test]
    fn a_dot_keeps_its_hardest_press() {
        for brush in Brush::ALL {
            let s = stroke(brush, &[(5., 5., 0.1), (5., 5., 0.8), (5.01, 5., 0.3)]);
            assert_eq!(s.points().len(), 1);
            assert_eq!(s.points()[0].pressure, 0.8);
            assert_eq!(s.segments().count(), 1);
            assert!(s.bounds().unwrap().width() > 0.0);
        }
    }

    #[test]
    fn strokes_can_be_moved_scaled_and_picked() {
        let s = stroke(Brush::Technical, &[(0., 0., 0.5), (10., 0., 0.5), (20., 0., 0.5)]);
        let moved = s.transformed(Affine::translate((5., 7.)));
        assert_eq!((moved.points()[0].pos, moved.style.width), (Point::new(5., 7.), 2.0));
        assert_eq!(s.transformed(Affine::scale(3.0)).style.width, 6.0);
        assert_eq!(s.transformed(Affine::new([-1., 0., 0., 1., 0., 0.])).style.width, 2.0, "a mirror keeps the width");
        assert!(s.is_inside(&Rect::new(-1., -1., 12., 1.).to_path(0.1)));
        assert!(!s.is_inside(&Rect::new(-1., -1., 5., 1.).to_path(0.1)));
    }

    #[test]
    fn morphing_starts_and_ends_at_the_strokes() {
        let bent = stroke(Brush::Fountain, &[(0., 0., 0.2), (10., 10., 0.4), (20., 0., 0.6)]);
        let line = stroke(Brush::Fountain, &[(0., 5., 0.5), (20., 5., 0.5)]);
        for (t, like) in [(0.0, &bent), (1.0, &line)] {
            let m = bent.morph(&line, t);
            assert!(m.points().iter().all(|p| like.touches(p.pos, 0.01)), "at {t}");
            let ends = |s: &Stroke| (s.points()[0].pos, s.points().last().unwrap().pos);
            assert!(ends(&m).0.distance(ends(like).0) < 1e-6 && ends(&m).1.distance(ends(like).1) < 1e-6);
        }
        assert!(stroke(Brush::Fountain, &[(1., 1., 0.5)]).morph(&line, 0.5).points().len() > 1);
    }

    #[test]
    fn simplifying_changes_nothing_you_can_see() {
        // Like a pen that sends 200 points a second.
        let dense: Vec<_> = (0..400).map(|i| f64::from(i) / 25.0).map(|t| (t * 5.0, (t * 2.0).sin() * 6.0, 0.4 + 0.2 * t.sin())).collect();
        let dense = stroke(Brush::Fountain, &dense);
        assert!(dense.simplified().points().len() * 2 < dense.points().len(), "{}", dense.simplified().points().len());
        for s in [dense, scribble(Brush::Fountain)] {
            let small = s.simplified();
            for p in s.points() {
                let off = small.points().windows(2).map(|w| Line::new(w[0].pos, w[1].pos).nearest(p.pos, 1e-9).distance_sq.sqrt());
                assert!(off.fold(f64::MAX, f64::min) < 0.041);
            }
            assert_eq!((small.points()[0], small.points().last()), (s.points()[0], s.points().last()));
        }
        for few in [&[][..], &[(1., 1., 0.5)], &[(1., 1., 0.5), (2., 2., 0.5)]] {
            let s = stroke(Brush::Fountain, few);
            assert_eq!(s.simplified(), s);
        }
        let straight: Vec<_> = (0..50).map(|x| (f64::from(x), 0., 0.5)).collect();
        assert_eq!(stroke(Brush::Fountain, &straight).simplified().points().len(), 2);
    }

    #[test]
    fn broken_input_is_ignored() {
        let s = stroke(Brush::Fountain, &[(f64::NAN, 0., 0.5), (0., 0., f64::NAN)]);
        assert!(s.points().is_empty() && s.bounds().is_none() && !s.touches(Point::ZERO, 9.0) && s.without(Point::ZERO, 9.0).is_none());
        assert_eq!(stroke(Brush::Fountain, &[(0., 0., 7.0)]).points()[0].pressure, 1.0);
    }

    #[test]
    fn touching_counts_the_width_of_the_ink() {
        let s = stroke(Brush::Marker, &[(0., 0., 0.5), (10., 0., 0.5)]);
        assert!(s.touches(Point::new(5., 1.9), 1.0));
        assert!(!s.touches(Point::new(5., 2.1), 1.0));
        assert!(!s.touches(Point::new(12.1, 0.), 1.0));
    }

    #[test]
    fn erasing_the_middle_leaves_both_ends() {
        let s = stroke(Brush::Marker, &[(0., 0., 0.), (100., 0., 1.)]);
        let left = s.without(Point::new(50., 0.), 9.0).unwrap();
        // The ink is 2 wide, so its round ends reach 1 into the gap.
        let ends: Vec<_> = left.iter().map(|p| (p.points()[0].pos.x, p.points()[1].pos.x)).collect();
        assert_eq!(ends, [(0.0, 40.0), (60.0, 100.0)]);
        assert!((left[0].points()[1].pressure - 0.4).abs() < 1e-9, "pressure goes on as it was");
        assert!(left.iter().all(|p| !p.touches(Point::new(50., 0.), 8.99)));
    }

    #[test]
    fn erasing_across_many_short_pieces() {
        let points: Vec<_> = (0..=100).map(|x| (f64::from(x), 0., 0.5)).collect();
        let s = stroke(Brush::Fountain, &points);
        let left = s.without(Point::new(50.3, 0.), 5.0).unwrap();
        assert_eq!(left.len(), 2);
        assert_eq!((left[0].points()[0].pos.x, left[1].points().last().unwrap().pos.x), (0.0, 100.0));
        assert!(left.iter().all(|p| !p.touches(Point::new(50.3, 0.), 4.99)));
    }

    #[test]
    fn erasing_ends_dots_and_misses() {
        let s = stroke(Brush::Marker, &[(0., 0., 0.5), (100., 0., 0.5)]);
        assert_eq!(s.without(Point::ZERO, 9.0).unwrap().len(), 1);
        assert_eq!(s.without(Point::new(50., 0.), 80.0), Some(vec![]));
        assert_eq!(s.without(Point::new(50., 30.), 9.0), None);
        assert_eq!(stroke(Brush::Marker, &[(0., 0., 0.5)]).without(Point::new(1., 0.), 3.0), Some(vec![]));
    }
}
