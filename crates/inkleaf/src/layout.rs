//! Where the pages are in the scrolled area. One continuous column, centred.

use kurbo::{Point, Rect, Size};
use std::ops::Range;

pub const MARGIN: f64 = 16.0;
/// Room above the first page and below the last one, so that the floating
/// controls don't cover them.
pub const TOP: f64 = 112.0;
pub const BOTTOM: f64 = 68.0;
const GAP: f64 = 14.0;

pub struct Layout {
    pub pages: Vec<Rect>,
    pub size: Size,
}

impl Layout {
    /// `scale` is in pixels per point.
    pub fn new(pages: impl Iterator<Item = Size>, scale: f64, available_width: f64) -> Self {
        let sizes: Vec<Size> = pages.map(|s| s * scale).collect();
        let widest = sizes.iter().map(|s| s.width).fold(0.0, f64::max);
        let width = available_width.max(widest + 2.0 * MARGIN);
        let mut y = TOP;
        let pages = sizes.iter().map(|size| {
            let rect = Rect::from_origin_size((((width - size.width) / 2.0).round(), y.round()), *size);
            y += size.height + GAP;
            rect
        });
        let pages: Vec<Rect> = pages.collect();
        Self { pages, size: Size::new(width, (y - GAP + BOTTOM).ceil()) }
    }

    pub fn page_at(&self, point: Point) -> Option<usize> {
        let page = self.nearest(point.y);
        self.pages.get(page)?.contains(point).then_some(page)
    }

    /// The page at this height, or the next one if it is between two.
    pub fn nearest(&self, y: f64) -> usize {
        self.pages.partition_point(|p| p.y1 <= y).min(self.pages.len().saturating_sub(1))
    }

    pub fn visible(&self, top: f64, bottom: f64) -> Range<usize> {
        let first = self.pages.partition_point(|p| p.y1 <= top);
        first..self.pages.partition_point(|p| p.y0 < bottom).max(first)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout(scale: f64, width: f64) -> Layout {
        Layout::new([Size::new(100., 200.), Size::new(200., 100.), Size::new(100., 200.)].into_iter(), scale, width)
    }

    #[test]
    fn pages_are_centred_and_do_not_overlap() {
        for (scale, width) in [(1.0, 0.0), (1.0, 900.0), (3.3, 500.0)] {
            let l = layout(scale, width);
            assert!(l.size.width >= width);
            for p in &l.pages {
                assert!((p.center().x - l.size.width / 2.0).abs() <= 0.5 && p.x0 >= MARGIN - 0.5);
            }
            assert!(l.pages.windows(2).all(|w| w[1].y0 > w[0].y1));
            assert!(l.pages[2].y1 < l.size.height);
        }
    }

    #[test]
    fn points_find_their_page() {
        let l = layout(1.0, 0.0);
        for (i, p) in l.pages.iter().enumerate() {
            assert_eq!(l.page_at(p.center()), Some(i));
        }
        let between = Point::new(l.pages[0].center().x, l.pages[0].y1 + 1.0);
        assert_eq!(l.page_at(between), None);
        assert_eq!(l.nearest(between.y), 1);
        assert_eq!(l.nearest(1e9), 2);
        assert_eq!(l.page_at(Point::new(0.0, 50.0)), None);
    }

    #[test]
    fn only_pages_in_view_are_visible() {
        let l = layout(1.0, 0.0);
        assert_eq!(l.visible(0.0, TOP + 1.0), 0..1);
        assert_eq!(l.visible(l.pages[0].y1 - 1.0, l.pages[1].y0 + 1.0), 0..2);
        assert_eq!(l.visible(l.pages[0].y1, l.pages[1].y0), 1..1);
        assert_eq!(l.visible(-1e9, 1e9), 0..3);
        assert!(l.visible(1e8, 1e9).is_empty());
    }
}
