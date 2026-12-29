//! Helpers for sketching: tidying shapes, symmetry, and a grid to hold on to.

use crate::{InkPoint, Shape, Stroke, paper::MM};
use kurbo::{Affine, Point, Rect, Size, Vec2};
use std::f64::consts::{FRAC_PI_4, PI};

/// Turns a rough line, rectangle or ellipse into a clean one. Anything else,
/// such as handwriting, is left alone.
pub fn tidy(stroke: &Stroke) -> Option<Stroke> {
    let points: Vec<Point> = stroke.points().iter().map(|p| p.pos).collect();
    let (first, last) = (*points.first()?, *points.last()?);
    let length: f64 = points.windows(2).map(|w| w[0].distance(w[1])).sum();
    if points.len() < 3 || length < 12.0 {
        return None;
    }

    let span = first.distance(last);
    if span > 0.92 * length {
        let along = (last - first) / span;
        let furthest = points.iter().map(|p| (*p - first).cross(along).abs()).fold(0.0, f64::max);
        return (furthest < 0.06 * span).then(|| {
            // A nearly level or upright line was meant to be one.
            let slope = along.atan2();
            let nearest = (slope / (PI / 2.0)).round() * (PI / 2.0);
            let end = if (slope - nearest).abs() < 0.05 { first + Vec2::from_angle(nearest) * span } else { last };
            Shape::Line.stroke(stroke.style, first, end)
        });
    }

    if span > 0.18 * length {
        return None;
    }
    let around = points.iter().fold(Rect::from_points(first, first), |r, p| r.union_pt(*p));
    if around.width().min(around.height()) < 0.12 * around.width().max(around.height()) {
        return None;
    }
    let mut doubled: f64 = points.windows(2).map(|w| w[0].to_vec2().cross(w[1].to_vec2())).sum();
    doubled += last.to_vec2().cross(first.to_vec2());
    let share = doubled.abs() / 2.0 / around.area();
    // How far the points are from the edge of each shape, for its size.
    let mean = |f: &dyn Fn(Vec2) -> f64| {
        let half = around.size().to_vec2() / 2.0;
        points.iter().map(|p| f(Vec2::new((p.x - around.center().x) / half.x, (p.y - around.center().y) / half.y))).sum::<f64>()
            / points.len() as f64
    };
    let off_ellipse = mean(&|v| (v.hypot() - 1.0).abs());
    let off_rectangle = mean(&|v| (v.x.abs().max(v.y.abs()) - 1.0).abs());
    let shape = match () {
        () if share > 0.82 && off_rectangle < 0.12 => Shape::Rectangle,
        () if (0.66..0.9).contains(&share) && off_ellipse < 0.12 => Shape::Ellipse,
        () => return None,
    };
    Some(shape.stroke(stroke.style, Point::new(around.x0, around.y0), Point::new(around.x1, around.y1)))
}

impl Shape {
    /// Where to end instead, for squares, circles, and lines at multiples of
    /// 45 degrees.
    pub fn regular_end(self, from: Point, to: Point) -> Point {
        let v = to - from;
        match self {
            Shape::Line | Shape::Arrow => {
                let direction = Vec2::from_angle((v.atan2() / FRAC_PI_4).round() * FRAC_PI_4);
                from + direction * v.dot(direction)
            }
            Shape::Rectangle | Shape::Ellipse => {
                let side = v.x.abs().max(v.y.abs());
                from + Vec2::new(side.copysign(v.x), side.copysign(v.y))
            }
        }
    }
}

/// The nearest corner of a grid like the one on squared and dotted paper,
/// counted from the middle of the page, as they are. `spacing` is in
/// millimetres.
pub fn snap(at: Point, page: Size, spacing: f64) -> Point {
    let step = spacing * MM;
    let near = |v: f64, length: f64| length / 2.0 + ((v - length / 2.0) / step).round() * step;
    Point::new(near(at.x, page.width), near(at.y, page.height))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Symmetry {
    #[default]
    Off,
    /// Left and right.
    Two,
    /// Also top and bottom.
    Four,
}

impl Symmetry {
    /// How to get the other strokes from the one that is drawn.
    pub fn mirrors(self, page: Size) -> Vec<Affine> {
        let sideways = Affine::new([-1.0, 0.0, 0.0, 1.0, page.width, 0.0]);
        let over = Affine::new([1.0, 0.0, 0.0, -1.0, 0.0, page.height]);
        match self {
            Symmetry::Off => vec![],
            Symmetry::Two => vec![sideways],
            Symmetry::Four => vec![sideways, over, sideways * over],
        }
    }
}

/// Steadies the line while it is drawn. Small, shaky movements are held back,
/// and large ones pass, so quick strokes don't trail behind the pen.
#[derive(Clone, Copy, Debug, Default)]
pub struct Smoother {
    last: Option<InkPoint>,
}

impl Smoother {
    /// Movements much smaller than `reach` hardly count. 0 changes nothing.
    pub fn next(&mut self, pos: Point, pressure: f64, reach: f64) -> InkPoint {
        let new = InkPoint { pos, pressure };
        let point = match self.last {
            Some(last) if reach > 0.0 => {
                let away = last.pos.distance(pos);
                last.lerp(new, away / (away + reach))
            }
            _ => new,
        };
        self.last = Some(point);
        point
    }
}

/// The turn that counts as a corner, which has to stay one.
const CORNER: f64 = 1.1;

impl Stroke {
    /// The stroke as a steady hand would have drawn it. Its ends and corners
    /// stay where they are. `strength` is about the size of the shaking, in
    /// points.
    pub fn steadied(&self, strength: f64) -> Stroke {
        // Shaking makes a line longer, which weakens the first round.
        self.steadied_once(strength).steadied_once(strength)
    }

    fn steadied_once(&self, strength: f64) -> Stroke {
        let step = 0.5;
        let length: f64 = self.points().windows(2).map(|w| w[0].pos.distance(w[1].pos)).sum();
        // Dots, and strokes that are too short to shake.
        if strength <= 0.0 || length < 4.0 * strength.max(step) {
            return self.clone();
        }
        let even = self.spread(((length / step).ceil() as usize + 1).clamp(3, 20_000));
        let step = length / (even.len() - 1) as f64;

        let mut steady = Stroke::new(self.style);
        let mut from = 0;
        for to in corners(&even, (3.0 * strength).max(1.5), step).into_iter().chain([even.len() - 1]) {
            let run = &even[from..=to];
            // Averaging makes curves smaller. Doing the same with what it took
            // away gives nearly all of that back, but not the shaking.
            let once = average(run, strength / step);
            let lost: Vec<InkPoint> = run
                .iter()
                .zip(&once)
                .map(|(p, q)| InkPoint { pos: (p.pos - q.pos).to_point(), pressure: p.pressure - q.pressure })
                .collect();
            for (p, back) in once.iter().zip(average(&lost, strength / step)) {
                steady.push(p.pos + back.pos.to_vec2(), p.pressure + back.pressure);
            }
            from = to;
        }
        steady
    }
}

/// Where the direction changes at once, looking this far to both sides.
fn corners(points: &[InkPoint], reach: f64, step: f64) -> Vec<usize> {
    let far = ((reach / step).round() as usize).max(1);
    let turn = |i: usize| {
        let (before, after) = (points[i].pos - points[i - far].pos, points[i + far].pos - points[i].pos);
        before.cross(after).atan2(before.dot(after)).abs()
    };
    let mut found: Vec<usize> = Vec::new();
    let mut i = far;
    while i + far < points.len() {
        if turn(i) > CORNER {
            // The sharpest place nearby.
            let end = (i + 2 * far).min(points.len() - far);
            let sharpest = (i..end).max_by(|a, b| turn(*a).total_cmp(&turn(*b))).unwrap_or(i);
            found.push(sharpest);
            i = sharpest + 2 * far;
        } else {
            i += 1;
        }
    }
    found
}

/// Mixes every point with those around it. Towards the ends there are fewer on
/// one side, and it takes as few from the other, so the ends don't move.
fn average(points: &[InkPoint], width: f64) -> Vec<InkPoint> {
    let far = (3.0 * width).ceil() as usize;
    let weights: Vec<f64> = (0..=far).map(|d| (-0.5 * (d as f64 / width).powi(2)).exp()).collect();
    let mixed = |i: usize| {
        let far = far.min(i).min(points.len() - 1 - i);
        let (mut pos, mut pressure, mut total) = (Vec2::ZERO, 0.0, 0.0);
        for (d, weight) in weights[..=far].iter().enumerate() {
            // The point itself counts once, and those around it on both sides.
            for p in [points[i - d], points[i + d]].iter().take(if d == 0 { 1 } else { 2 }) {
                pos += p.pos.to_vec2() * *weight;
                pressure += p.pressure * weight;
                total += weight;
            }
        }
        InkPoint { pos: (pos / total).to_point(), pressure: pressure / total }
    };
    (0..points.len()).map(mixed).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{A4, Brush, Color, InkStyle};

    /// A shape with an unsteady hand.
    fn rough(points: impl Iterator<Item = (f64, f64)>) -> Stroke {
        let mut s = Stroke::new(InkStyle::new(Brush::Fountain, Color { r: 0, g: 0, b: 0 }, 1.0));
        for (i, (x, y)) in points.enumerate() {
            let shake = |k: f64| (i as f64 * k).sin() * 1.2;
            s.push(Point::new(x + shake(1.7), y + shake(2.3)), 0.6);
        }
        s
    }
    fn along(corners: &[(f64, f64)]) -> impl Iterator<Item = (f64, f64)> + '_ {
        corners.windows(2).flat_map(|w| {
            (0..25).map(move |i| f64::from(i) / 25.0).map(move |t| (w[0].0 + (w[1].0 - w[0].0) * t, w[0].1 + (w[1].1 - w[0].1) * t))
        })
    }

    #[test]
    fn rough_shapes_become_clean() {
        let line = tidy(&rough(along(&[(10., 10.), (150., 90.)]))).unwrap();
        assert_eq!(line.points().len(), 2);
        let level = tidy(&rough(along(&[(10., 50.), (200., 53.)]))).unwrap();
        assert!((level.points()[0].pos.y - level.points()[1].pos.y).abs() < 1e-6);
        let rectangle = tidy(&rough(along(&[(10., 10.), (150., 12.), (149., 90.), (11., 89.), (11., 13.)]))).unwrap();
        assert_eq!(rectangle.points().len(), 5);
        let ellipse = tidy(&rough((0..90).map(|i| f64::from(i) * 0.07).map(|a| (100. + 70. * a.cos(), 100. + 40. * a.sin())))).unwrap();
        assert!(ellipse.points().len() > 20);
        let b = ellipse.bounds().unwrap();
        assert!((b.width() - 141.0).abs() < 5.0 && (b.height() - 81.0).abs() < 5.0, "{b:?}");
    }

    #[test]
    fn handwriting_stays_as_it_is() {
        let wave = (0..100).map(f64::from).map(|i| (i, 20.0 * (i / 8.0).sin()));
        let corner = [(0., 0.), (60., 0.), (60., 60.)];
        let triangle = [(0., 0.), (100., 0.), (50., 80.), (2., 2.)];
        let spiral = (0..200).map(|i| f64::from(i) / 12.0).map(|t| (t.cos() * t * 4.0, t.sin() * t * 4.0));
        assert!(tidy(&rough(wave)).is_none());
        assert!(tidy(&rough(along(&corner))).is_none());
        assert!(tidy(&rough(along(&triangle))).is_none());
        assert!(tidy(&rough(spiral)).is_none());
        assert!(tidy(&rough([(5., 5.), (6., 6.), (7., 5.)].into_iter())).is_none(), "too small to tell");
    }

    #[test]
    fn regular_shapes_have_even_sides() {
        let from = Point::new(10., 10.);
        for to in [Point::new(50., 30.), Point::new(-50., 20.), Point::new(0., -40.)] {
            for shape in [Shape::Rectangle, Shape::Ellipse] {
                let v = shape.regular_end(from, to) - from;
                assert!((v.x.abs() - v.y.abs()).abs() < 1e-9 && v.x.signum() == (to.x - from.x).signum());
            }
            let v = Shape::Line.regular_end(from, to) - from;
            let turns = v.atan2() / FRAC_PI_4;
            assert!((turns - turns.round()).abs() < 1e-9);
        }
    }

    #[test]
    fn the_grid_is_the_one_on_the_paper() {
        let corner = snap(Point::new(100., 100.), A4, 7.0);
        let lines = &crate::Paper { spacing: 7.0, ..crate::Paper::new(crate::Pattern::Squared) }.rules(A4)[0].lines;
        assert!(lines.iter().any(|l| (l.p0.x - corner.x).abs() < 1e-6 && (l.p1.x - corner.x).abs() < 1e-6));
        // The paper counts from below and the grid from above.
        assert!(lines.iter().any(|l| (l.p0.y - (A4.height - corner.y)).abs() < 1e-6 && (l.p1.y - l.p0.y).abs() < 1e-6));
    }

    #[test]
    fn mirrored_twice_is_where_it_started() {
        let p = Point::new(12., 34.);
        assert!(Symmetry::Off.mirrors(A4).is_empty());
        for m in Symmetry::Four.mirrors(A4) {
            assert!((m * (m * p)).distance(p) < 1e-9 && (m * p).distance(p) > 1.0);
        }
    }

    #[test]
    fn small_movements_are_held_back_and_large_ones_pass() {
        let follow = |size: f64, reach: f64| {
            let mut s = Smoother::default();
            s.next(Point::ZERO, 0.5, reach);
            s.next(Point::new(size, 0.0), 0.5, reach).pos.x / size
        };
        assert_eq!(follow(0.3, 0.0), 1.0, "nothing changes when it is off");
        assert!(follow(0.3, 3.0) < 0.1 && follow(40.0, 3.0) > 0.9);
        // However fast the pen goes, the line is never far behind.
        let mut s = Smoother::default();
        let behind = (0..200).map(|i| Point::new(f64::from(i) * 5.0, 0.0)).map(|p| p.distance(s.next(p, 0.5, 3.0).pos));
        assert!(behind.fold(0.0, f64::max) < 6.0);
    }

    /// How far a stroke is from a shape, at most.
    fn off(s: &Stroke, distance: impl Fn(Point) -> f64) -> f64 {
        s.points().iter().map(|p| distance(p.pos)).fold(0.0, f64::max)
    }
    /// Shaking of about half a point, as from a hand.
    fn shaky(points: impl Iterator<Item = (f64, f64)>) -> Stroke {
        let mut s = Stroke::new(InkStyle::new(Brush::Fountain, Color { r: 0, g: 0, b: 0 }, 1.0));
        for (i, (x, y)) in points.enumerate() {
            let i = i as f64;
            s.push(Point::new(x + 0.5 * (i * 2.1).sin(), y + 0.5 * (i * 1.3).cos()), 0.5 + 0.1 * (i * 1.9).sin());
        }
        s
    }

    #[test]
    fn a_shaky_line_becomes_steady() {
        let s = shaky((0..300).map(|i| (f64::from(i) * 0.5, 0.0)));
        let steady = s.steadied(1.2);
        let middle = |s: &Stroke| {
            let ys: Vec<f64> = s.points().iter().filter(|p| (10.0..140.0).contains(&p.pos.x)).map(|p| p.pos.y).collect();
            ys.iter().fold(0.0, |a: f64, y| a.max(y.abs()))
        };
        assert!(middle(&steady) < 0.25 * middle(&s), "{} of {}", middle(&steady), middle(&s));
        let ends = |s: &Stroke| (s.points()[0].pos, s.points().last().unwrap().pos);
        assert!(ends(&steady).0.distance(ends(&s).0) < 1e-6 && ends(&steady).1.distance(ends(&s).1) < 1e-6);
    }

    #[test]
    fn small_letters_keep_their_size_and_shape() {
        // A loop as in an e, 5 points across.
        let circle = |r: f64| shaky((0..80).map(move |i| f64::from(i) * 0.08).map(move |a| (r * a.cos(), r * a.sin())));
        let steady = circle(2.5).steadied(0.6);
        let radius: f64 = steady.points().iter().map(|p| p.pos.to_vec2().hypot()).sum::<f64>() / steady.points().len() as f64;
        assert!((radius - 2.5).abs() < 0.2, "{radius}");
        assert!(off(&steady, |p| (p.to_vec2().hypot() - 2.5).abs()) < 0.7);
    }

    #[test]
    fn corners_stay_sharp() {
        let mut s = Stroke::new(InkStyle::new(Brush::Fountain, Color { r: 0, g: 0, b: 0 }, 1.0));
        for (x, y) in along(&[(0., 0.), (30., 40.), (60., 0.)]).chain([(60., 0.)]) {
            s.push(Point::new(x, y), 0.5);
        }
        let steady = s.steadied(1.2);
        let tip = steady.points().iter().map(|p| p.pos.distance(Point::new(30., 40.))).fold(f64::MAX, f64::min);
        assert!(tip < 0.5, "the tip of a v is cut by {tip}");
    }

    #[test]
    fn steadying_is_harmless_for_anything() {
        for points in [vec![], vec![(1., 1.)], vec![(1., 1.), (2., 2.)], vec![(0., 0.); 9], vec![(0., 0.), (500., 0.)]] {
            let mut s = Stroke::new(InkStyle::new(Brush::Marker, Color { r: 0, g: 0, b: 0 }, 1.0));
            points.iter().for_each(|(x, y)| s.push(Point::new(*x, *y), 0.5));
            for strength in [0.0, 0.5, 5.0] {
                let steady = s.steadied(strength);
                assert!(steady.points().iter().all(|p| p.pos.is_finite()) && steady.points().is_empty() == s.points().is_empty());
            }
            assert_eq!(s.steadied(0.0), s);
        }
    }
}
