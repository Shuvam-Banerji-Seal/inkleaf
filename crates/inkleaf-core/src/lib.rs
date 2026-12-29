//! What Inkleaf knows about annotations: strokes, pressure, diagrams,
//! paper and undo.
//!
//! Positions are in PDF user space, in points, with y pointing up. That is how
//! the file stores them, so zoom, rotation and screen density never touch them.

mod diagram;
mod ink;
mod layer;
mod paint;
mod paper;
mod shape;
mod sketch;

pub use diagram::{Connector, End, Fill, Label, Node, NodeId, NodeShape, Route, Template, Tips, template};
pub use ink::{Brush, Color, InkPoint, InkStyle, Stroke};
pub use layer::{Annotation, AnnotationId, AnnotationLayer, Content, Revision};
pub use paint::{Blend, Paint};
pub use paper::{A4, Paper, Pattern, Rule, Sheet};
pub use shape::Shape;
pub use sketch::{Smoother, Symmetry, snap, tidy};
