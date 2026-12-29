use crate::{InkPoint, InkStyle, Stroke};
use kurbo::{Affine, Point, Vec2};
use std::f64::consts::TAU;

/// Shapes are strokes too, so everything that works for ink works for them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Line,
    Arrow,
    Rectangle,
    Ellipse,
}

impl Shape {
    pub const ALL: [Shape; 4] = [Shape::Line, Shape::Arrow, Shape::Rectangle, Shape::Ellipse];

    /// The shape between two opposite corners, or from one end to the other.
    pub fn stroke(self, style: InkStyle, from: Point, to: Point) -> Stroke {
        let mut stroke = Stroke::new(style);
        let mut go = |x: f64, y: f64| stroke.push(Point::new(x, y), InkPoint::NO_PRESSURE);
        match self {
            Shape::Line => {
                go(from.x, from.y);
                go(to.x, to.y);
            }
            Shape::Arrow => {
                go(from.x, from.y);
                go(to.x, to.y);
                let along = to - from;
                if along != Vec2::ZERO {
                    let length = (6.0 + 3.0 * style.width).min(along.hypot() * 0.5);
                    let back = -along.normalize() * length;
                    // One line there and back again, 27 degrees to each side.
                    for side in [0.47, -0.47] {
                        let end = Affine::rotate_about(side, to) * (to + back);
                        go(end.x, end.y);
                        go(to.x, to.y);
                    }
                }
            }
            Shape::Rectangle => {
                for (x, y) in [(from.x, from.y), (to.x, from.y), (to.x, to.y), (from.x, to.y), (from.x, from.y)] {
                    go(x, y);
                }
            }
            Shape::Ellipse => {
                let (center, radius) = (from.midpoint(to), (to - from) / 2.0);
                // Enough corners that none of them shows.
                let steps = (radius.hypot() * 1.5).clamp(24.0, 240.0) as u32;
                for i in 0..=steps {
                    let (sin, cos) = (TAU * f64::from(i) / f64::from(steps)).sin_cos();
                    go(center.x + radius.x * cos, center.y + radius.y * sin);
                }
            }
        }
        stroke
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Brush, Color};

    fn draw(shape: Shape, from: (f64, f64), to: (f64, f64)) -> Stroke {
        shape.stroke(InkStyle::new(Brush::Ballpoint, Color { r: 0, g: 0, b: 0 }, 2.0), from.into(), to.into())
    }

    #[test]
    fn shapes_fill_the_dragged_area_in_any_direction() {
        for shape in Shape::ALL {
            for (from, to) in [((10., 20.), (110., 80.)), ((110., 80.), (10., 20.)), ((110., 20.), (10., 80.))] {
                let b = draw(shape, from, to).bounds().unwrap();
                for (got, want) in [(b.x0, 9.), (b.y0, 19.), (b.x1, 111.), (b.y1, 81.)] {
                    assert!((got - want).abs() < 0.2, "{shape:?} {from:?} {to:?}: {b:?}");
                }
            }
        }
    }

    #[test]
    fn an_arrow_has_its_head_at_the_end() {
        let points = draw(Shape::Arrow, (0., 0.), (100., 0.)).points().to_vec();
        let xs: Vec<_> = points.iter().map(|p| p.pos.x).collect();
        assert!(xs[0] == 0.0 && xs[1] == 100.0 && xs[2] > 85.0 && xs[2] < 95.0 && xs[4] == xs[2]);
        assert!((points[2].pos.y + points[4].pos.y).abs() < 1e-9 && points[2].pos.y != 0.0);
    }

    #[test]
    fn round_and_rectangular_shapes_are_closed_and_empty_inside() {
        for shape in [Shape::Rectangle, Shape::Ellipse] {
            let s = draw(shape, (0., 0.), (100., 60.));
            assert!(s.points()[0].pos.distance(s.points().last().unwrap().pos) < 1e-6);
            assert!(!s.touches(Point::new(50., 30.), 20.0));
        }
    }

    #[test]
    fn a_shape_without_size_is_harmless() {
        for shape in Shape::ALL {
            assert_eq!(draw(shape, (5., 5.), (5., 5.)).points().len(), 1);
        }
    }
}
