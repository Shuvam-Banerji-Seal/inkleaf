use crate::Color;
use kurbo::BezPath;

/// One step of drawing an annotation. The screen and the file are both made
/// from these, which is why they look the same.
#[derive(Clone, Debug)]
pub struct Paint {
    pub path: BezPath,
    /// Follow the path with a round pen of this width, dashed or not. Without
    /// one, fill the path and count overlaps once (the nonzero rule).
    pub pen: Option<(f64, bool)>,
    pub color: Color,
    pub opacity: f64,
    pub blend: Blend,
}

/// How a colour goes together with what is below it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blend {
    /// Covers it.
    Normal,
    /// Darkens it, like a highlighter. White changes nothing.
    Multiply,
    /// Lightens it. Black changes nothing.
    Screen,
    /// White turns every colour into its opposite.
    Difference,
}

impl Paint {
    pub fn fill(path: BezPath, color: Color) -> Self {
        Self { path, pen: None, color, opacity: 1.0, blend: Blend::Normal }
    }

    pub fn line(path: BezPath, width: f64, color: Color) -> Self {
        Self { pen: Some((width, false)), ..Self::fill(path, color) }
    }

    /// Lengths of the dashes and the gaps between them, for a pen this wide.
    pub fn dashes(width: f64) -> [f64; 2] {
        [3.0 + 2.0 * width, 3.0 + 2.5 * width]
    }
}
