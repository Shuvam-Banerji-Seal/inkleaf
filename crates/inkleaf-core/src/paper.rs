use crate::{Blend, Color, Paint};
use kurbo::{Affine, BezPath, Line, Point, Rect, Shape, Size, Vec2};
use std::f64::consts::{FRAC_PI_2, FRAC_PI_6};

/// Points per millimetre.
pub(crate) const MM: f64 = 72.0 / 25.4;
pub const A4: Size = Size::new(210.0 * MM, 297.0 * MM);

const WHITE: Color = Color { r: 0xff, g: 0xff, b: 0xff };
const BLUE_GREY: Color = Color { r: 0xa9, g: 0xbb, b: 0xd3 };
const RED: Color = Color { r: 0xeb, g: 0xa5, b: 0xa5 };

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pattern {
    Plain,
    Ruled,
    Squared,
    Dotted,
    /// Fine squares with stronger lines at every fifth and tenth, for graphs.
    Millimetre,
    /// Triangles, for drawing in three dimensions.
    Isometric,
    /// Lines, with room for keywords beside them and a summary below.
    Cornell,
    /// Staves.
    Music,
}

impl Pattern {
    pub const ALL: [Pattern; 8] = [
        Pattern::Plain,
        Pattern::Ruled,
        Pattern::Squared,
        Pattern::Dotted,
        Pattern::Millimetre,
        Pattern::Isometric,
        Pattern::Cornell,
        Pattern::Music,
    ];

    /// The name in files and settings. Never change one.
    pub fn id(self) -> &'static str {
        match self {
            Pattern::Plain => "plain",
            Pattern::Ruled => "ruled",
            Pattern::Squared => "squared",
            Pattern::Dotted => "dotted",
            Pattern::Millimetre => "millimetre",
            Pattern::Isometric => "isometric",
            Pattern::Cornell => "cornell",
            Pattern::Music => "music",
        }
    }

    pub fn from_id(id: &str) -> Option<Pattern> {
        Pattern::ALL.into_iter().find(|p| p.id() == id)
    }

    /// In millimetres.
    pub fn usual_spacing(self) -> f64 {
        match self {
            Pattern::Ruled | Pattern::Cornell => 8.0,
            Pattern::Millimetre => 10.0,
            Pattern::Music => 2.0,
            Pattern::Plain | Pattern::Squared | Pattern::Dotted | Pattern::Isometric => 5.0,
        }
    }

    /// The smallest and largest spacing that makes sense, in millimetres.
    pub fn spacing_range(self) -> (f64, f64) {
        match self {
            Pattern::Music => (1.5, 4.0),
            Pattern::Millimetre => (5.0, 25.0),
            _ => (3.0, 20.0),
        }
    }

    /// Whether a line down the left side makes sense.
    pub fn can_have_margin(self) -> bool {
        matches!(self, Pattern::Ruled | Pattern::Squared | Pattern::Dotted)
    }
}

/// What is printed on a page to write on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Paper {
    pub pattern: Pattern,
    /// Between lines, dots or squares, in millimetres.
    pub spacing: f64,
    /// A line down the left side.
    pub margin: bool,
    pub lines: Color,
    pub sheet: Color,
}

/// Lines that look the same. Those without length are dots.
pub struct Rule {
    pub lines: Vec<Line>,
    pub width: f64,
    pub color: Color,
}

impl Paper {
    pub fn new(pattern: Pattern) -> Self {
        Self { pattern, spacing: pattern.usual_spacing(), margin: pattern == Pattern::Ruled, lines: BLUE_GREY, sheet: WHITE }
    }

    /// Everything to print on a page of this size, bottom layer first.
    pub fn rules(&self, size: Size) -> Vec<Rule> {
        let page = size.to_rect();
        let (least, most) = self.pattern.spacing_range();
        // Whatever a file or a setting says, never millions of lines.
        let spacing = if self.spacing.is_finite() { self.spacing.clamp(least, most) } else { least } * MM;
        let clear = self.lines;
        let faint = mix(self.lines, self.sheet);
        let red = if luma(self.sheet) < 100.0 { mix(RED, self.sheet) } else { RED };
        let grid = |step: f64, width, color| {
            let lines = hatch(page, 0.0, step).chain(hatch(page, FRAC_PI_2, step)).collect();
            Rule { lines, width, color }
        };
        // From the top, leaving room for a title.
        let level = |to: f64| {
            let (mut lines, mut y) = (Vec::new(), size.height - (17.0 * MM + spacing));
            while y > to * MM {
                lines.push(Line::new((0.0, y), (size.width, y)));
                y -= spacing;
            }
            Rule { lines, width: 0.6, color: clear }
        };
        let mut rules = match self.pattern {
            Pattern::Plain => vec![],
            Pattern::Ruled => vec![level(8.0)],
            Pattern::Squared => vec![grid(spacing, 0.5, clear)],
            Pattern::Dotted => {
                let (across, up) = (steps(size.width, spacing), steps(size.height, spacing));
                let dots = up.iter().flat_map(|y| across.iter().map(move |x| Point::new(*x, *y)));
                vec![Rule { lines: dots.map(|p| Line::new(p, p)).collect(), width: 1.3, color: clear }]
            }
            Pattern::Millimetre => vec![grid(spacing / 10.0, 0.25, faint), grid(spacing / 2.0, 0.5, faint), grid(spacing, 0.7, clear)],
            Pattern::Isometric => {
                let lines = [FRAC_PI_2, FRAC_PI_6, -FRAC_PI_6].into_iter().flat_map(|angle| hatch(page, angle, spacing));
                vec![Rule { lines: lines.collect(), width: 0.5, color: clear }]
            }
            Pattern::Cornell => {
                // In proportion, so that it works on small pages as well.
                let (cue, summary) = (size.width * 0.26, size.height * 0.15);
                let frame =
                    vec![Line::new((cue, summary), (cue, size.height - 17.0 * MM)), Line::new((0.0, summary), (size.width, summary))];
                vec![level(summary / MM + 3.0), Rule { lines: frame, width: 1.0, color: red }]
            }
            Pattern::Music => {
                let (side, mut top) = (12.0 * MM, size.height - 20.0 * MM);
                let mut lines = Vec::new();
                while top - 4.0 * spacing > 10.0 * MM {
                    lines.extend((0..5).map(|i| top - f64::from(i) * spacing).map(|y| Line::new((side, y), (size.width - side, y))));
                    // Five lines, and twice their height to the next stave.
                    top -= 11.0 * spacing;
                }
                vec![Rule { lines, width: 0.6, color: clear }]
            }
        };
        if self.margin && self.pattern.can_have_margin() {
            let x = 22.0 * MM;
            rules.push(Rule { lines: vec![Line::new((x, 0.0), (x, size.height))], width: 0.8, color: red });
        }
        rules
    }
}

/// Paper that was put on a page later on. The page itself stays as it is.
#[derive(Clone, Debug, PartialEq)]
pub struct Sheet {
    pub paper: Paper,
    /// The size of the page as it is shown.
    pub size: Size,
    /// From the page as it is shown, but with y pointing up, to PDF user space.
    pub place: Affine,
    /// Hides what is below. For pages that only have other paper on them.
    pub covers: bool,
}

impl Sheet {
    /// Whether black text would vanish on this paper. It becomes light then.
    pub fn is_dark(&self) -> bool {
        luma(self.paper.sheet) < 110.0
    }

    /// The paper on its own.
    pub fn plain_paints(&self) -> Vec<Paint> {
        let mut paints = vec![Paint::fill(self.place * self.size.to_rect().to_path(0.1), self.paper.sheet)];
        for rule in self.paper.rules(self.size) {
            let mut path = BezPath::new();
            for line in rule.lines {
                path.move_to(self.place * line.p0);
                path.line_to(self.place * line.p1);
            }
            paints.push(Paint::line(path, rule.width, rule.color));
        }
        paints
    }

    /// The paper as it goes together with the page, which may well have a
    /// white background of its own.
    pub fn paints(&self) -> Vec<Paint> {
        let mut paints = self.plain_paints();
        if self.covers {
            return paints;
        }
        let dark = self.is_dark();
        for (i, paint) in paints.iter_mut().enumerate() {
            paint.blend = if dark { Blend::Screen } else { Blend::Multiply };
            // The lines come on top of the sheet, which has been blended with
            // the page already. So take its part out of them.
            if i > 0 {
                let part = |line: u8, sheet: u8| {
                    let (line, sheet) = (f64::from(line) / 255.0, f64::from(sheet) / 255.0);
                    let alone = if dark { 1.0 - (1.0 - line) / (1.0 - sheet).max(0.01) } else { line / sheet.max(0.01) };
                    (alone.clamp(0.0, 1.0) * 255.0).round() as u8
                };
                let (l, s) = (paint.color, self.paper.sheet);
                paint.color = Color { r: part(l.r, s.r), g: part(l.g, s.g), b: part(l.b, s.b) };
            }
        }
        if dark {
            // Most pages have no background, and then there is nothing to turn
            // into its opposite. Multiplying with white gives them one, and
            // changes nothing else.
            let white = Paint::fill(paints[0].path.clone(), WHITE);
            let background = Paint { blend: Blend::Multiply, ..white.clone() };
            paints.splice(0..0, [background, Paint { blend: Blend::Difference, ..white }]);
        }
        paints
    }
}

fn mix(a: Color, b: Color) -> Color {
    let half = |a: u8, b: u8| a.midpoint(b);
    Color { r: half(a.r, b.r), g: half(a.g, b.g), b: half(a.b, b.b) }
}

fn luma(c: Color) -> f64 {
    0.3 * f64::from(c.r) + 0.6 * f64::from(c.g) + 0.1 * f64::from(c.b)
}

/// Positions with the same distance, going out from the middle, so that both
/// margins are the same.
fn steps(length: f64, step: f64) -> Vec<f64> {
    let count = (length / 2.0 / step).floor() as i32;
    (-count..=count).map(|i| length / 2.0 + f64::from(i) * step).collect()
}

/// Parallel lines across a page, one of them through its middle.
fn hatch(page: Rect, angle: f64, step: f64) -> impl Iterator<Item = Line> {
    let along = Vec2::from_angle(angle);
    let count = (page.size().to_vec2().hypot() / 2.0 / step).floor() as i32;
    (-count..=count).filter_map(move |i| clip(page, page.center() + along.turn_90() * (f64::from(i) * step), along))
}

/// The part of an endless line that is on the page.
fn clip(page: Rect, through: Point, along: Vec2) -> Option<Line> {
    let (mut from, mut to) = (f64::NEG_INFINITY, f64::INFINITY);
    for (start, direction, low, high) in [(through.x, along.x, page.x0, page.x1), (through.y, along.y, page.y0, page.y1)] {
        if direction.abs() < 1e-9 {
            if start < low || start > high {
                return None;
            }
            continue;
        }
        let (a, b) = ((low - start) / direction, (high - start) / direction);
        (from, to) = (from.max(a.min(b)), to.min(a.max(b)));
    }
    (to - from > 1e-6).then(|| Line::new(through + along * from, through + along * to))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_printed_beside_the_page() {
        for size in [A4, Size::new(A4.height, A4.width), Size::new(300.0, 300.0)] {
            let page = size.to_rect().inflate(1e-6, 1e-6);
            for pattern in Pattern::ALL {
                for spacing in [0.0, 3.0, 11.5, 1e9, f64::NAN] {
                    let paper = Paper { spacing, ..Paper::new(pattern) };
                    let lines: Vec<Line> = paper.rules(size).into_iter().flat_map(|r| r.lines).collect();
                    assert!(lines.len() < 60_000, "{paper:?}");
                    let inside = |p: Point| p.x >= page.x0 && p.x <= page.x1 && p.y >= page.y0 && p.y <= page.y1;
                    assert!(lines.iter().all(|l| inside(l.p0) && inside(l.p1)), "{paper:?} on {size:?}");
                }
            }
        }
    }

    #[test]
    fn lines_are_as_far_apart_as_asked() {
        for (pattern, spacing) in [(Pattern::Ruled, 6.5), (Pattern::Cornell, 9.0), (Pattern::Ruled, 12.0)] {
            let ys: Vec<f64> = Paper { spacing, ..Paper::new(pattern) }.rules(A4)[0].lines.iter().map(|l| l.p0.y).collect();
            assert!(ys.len() > 10 && ys.windows(2).all(|w| (w[0] - w[1] - spacing * MM).abs() < 1e-6));
        }
        assert_eq!(Paper::new(Pattern::Music).rules(A4)[0].lines.len() % 5, 0, "only whole staves");
    }

    #[test]
    fn squares_are_square_and_centred() {
        let rules = Paper::new(Pattern::Squared).rules(A4);
        let mut xs: Vec<_> = rules[0].lines.iter().filter(|l| (l.p0.x - l.p1.x).abs() < 1e-6).map(|l| l.p0.x).collect();
        let mut ys: Vec<_> = rules[0].lines.iter().filter(|l| (l.p0.y - l.p1.y).abs() < 1e-6).map(|l| l.p0.y).collect();
        for (all, length) in [(&mut xs, A4.width), (&mut ys, A4.height)] {
            all.sort_by(f64::total_cmp);
            assert!(all.windows(2).all(|w| (w[1] - w[0] - 5.0 * MM).abs() < 1e-6));
            assert!((all[0] - (length - all[all.len() - 1])).abs() < 1e-6);
        }
        assert_eq!((xs.len(), ys.len()), (43, 59));
    }

    #[test]
    fn isometric_lines_meet_in_the_same_points() {
        let lines = &Paper::new(Pattern::Isometric).rules(A4)[0].lines;
        // Where a rising and a falling line cross, there is an upright one.
        let slope = |l: &Line| (l.p1 - l.p0).normalize();
        let find = |angle: f64| lines.iter().filter(move |l| slope(l).cross(Vec2::from_angle(angle)).abs() < 1e-6);
        let upright: Vec<f64> = find(FRAC_PI_2).map(|l| l.p0.x).collect();
        for (a, b) in find(FRAC_PI_6).zip(find(-FRAC_PI_6)).skip(20).take(20) {
            let cross = a.crossing_point(*b).unwrap();
            if cross.x > 0.0 && cross.x < A4.width {
                assert!(upright.iter().any(|x| (x - cross.x).abs() < 1e-6), "nothing upright at {cross:?}");
            }
        }
    }
}
