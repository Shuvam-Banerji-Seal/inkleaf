//! The lasso, and what can be done with the ink it caught.

use super::{Canvas, input::Gesture, page_to_area};
use crate::text;
use gtk::{cairo, prelude::*, subclass::prelude::*};
use inkleaf_core::{AnnotationId, Content, InkStyle};
use kurbo::{Affine, BezPath, Point, Rect, Vec2};

/// Around the selected ink, in pixels.
const MARGIN: f64 = 8.0;
const HANDLE: f64 = 6.0;
/// Clear on paper of any colour.
const BLUE: (f64, f64, f64) = (0.21, 0.52, 0.89);

#[derive(Clone, Debug)]
pub struct Selection {
    pub page: usize,
    pub ids: Vec<AnnotationId>,
}

impl Canvas {
    pub fn has_selection(&self) -> bool {
        self.imp().selection.borrow().is_some()
    }

    pub fn clear_selection(&self) {
        if self.imp().selection.take().is_some() {
            self.queue_draw();
            self.emit_by_name::<()>("selection-changed", &[]);
        }
    }

    pub(super) fn select(&self, page: usize, ids: Vec<AnnotationId>) {
        self.imp().selection.replace((!ids.is_empty()).then_some(Selection { page, ids }));
        self.queue_draw();
        self.emit_by_name::<()>("selection-changed", &[]);
    }

    pub fn select_all(&self) {
        let page = self.current_page();
        let ids = self.imp().layer.borrow().on_page(page).filter(|a| a.content.level() > 0).map(|a| a.id).collect();
        self.select(page, ids);
    }

    /// The selected ink, bottom to top. Undo may have taken some of it away.
    pub(super) fn selected(&self) -> Vec<Content> {
        let selection = self.imp().selection.borrow();
        let Some(selection) = &*selection else { return vec![] };
        let layer = self.imp().layer.borrow();
        layer.on_page(selection.page).filter(|a| selection.ids.contains(&a.id)).map(|a| a.content.clone()).collect()
    }

    /// Where the selected ink is on the canvas.
    pub(super) fn selected_area(&self) -> Option<Rect> {
        let page = self.imp().selection.borrow().as_ref()?.page;
        let bounds = self.selected().iter().filter_map(Content::bounds).reduce(|a, b| a.union(b))?;
        let area = *self.layout().pages.get(page)?;
        Some(page_to_area(&self.pdf().pages()[page], area).transform_rect_bbox(bounds).inflate(MARGIN, MARGIN))
    }

    /// Changes what is selected as one step for undo. Lines follow the nodes
    /// they are attached to.
    pub(super) fn change_selected(&self, change: impl Fn(&Content) -> Option<Content>) {
        let Some(selection) = self.imp().selection.borrow().clone() else { return };
        {
            let mut layer = self.imp().layer.borrow_mut();
            // While text is typed there is a group already.
            let labelling = self.imp().labelling.get();
            if !labelling {
                layer.start_group();
            }
            layer.update(&selection.ids, change);
            layer.settle(selection.page);
            if !labelling {
                layer.end_group();
            }
        }
        self.edited(selection.page);
    }

    pub fn restyle_selected(&self, change: impl Fn(InkStyle) -> InkStyle) {
        self.change_selected(|c| Some(c.restyled(&change)));
    }

    /// Changes parts of a diagram, and sets their text again to match.
    pub fn change_parts(&self, change: impl Fn(Content) -> Content) {
        self.change_selected(|c| Some(text::refresh(change(c.clone()))));
    }

    pub fn delete_selected(&self) {
        let Some(page) = self.imp().selection.borrow().as_ref().map(|s| s.page) else { return };
        // Lines without the node they came from would be of no use.
        let following = self.imp().selection.borrow().as_ref().map_or_else(Vec::new, |s| self.imp().layer.borrow().attached(&s.ids));
        if let Some(selection) = &mut *self.imp().selection.borrow_mut() {
            selection.ids.extend(following);
            selection.ids.dedup();
        }
        self.fade(page, self.selected());
        self.change_selected(|_| None);
        self.clear_selection();
    }

    pub fn copy_selected(&self) {
        let selected = self.selected();
        if !selected.is_empty() {
            self.tools().clipboard.replace(selected);
        }
    }

    /// Puts copied ink on the page in view, and selects it.
    pub fn paste(&self) {
        // Moved a little, so that you can see there are two.
        let by = Affine::translate((14.0, -14.0));
        let copies: Vec<Content> = self.tools().clipboard.borrow().iter().map(|c| c.transformed(by)).collect();
        if copies.is_empty() {
            return;
        }
        // The next one goes further.
        self.tools().clipboard.replace(copies.clone());
        let page = self.current_page();
        let ids = {
            let mut layer = self.imp().layer.borrow_mut();
            let copies = layer.as_copies(copies);
            layer.add_all(page, copies)
        };
        self.edited(page);
        self.select(page, ids);
    }

    pub fn duplicate_selected(&self) {
        if self.has_selection() {
            self.copy_selected();
            self.paste();
        }
    }

    /// What the pen does if it goes down on what is selected.
    pub(super) fn start_changing(&self, at: Point) -> Option<Gesture> {
        let area = self.selected_area()?;
        let corner = Point::new(area.x1, area.y1);
        if corner.distance(at) < 3.0 * HANDLE {
            let page = self.imp().selection.borrow().as_ref()?.page;
            // A single node can get any shape. Everything else keeps its own.
            return Some(match self.selected().as_slice() {
                [Content::Node(node)] => Gesture::Stretch { page, anchor: area.origin() + Vec2::new(MARGIN, MARGIN), node: node.clone() },
                _ => Gesture::Resize { anchor: area.origin(), start: corner, by: Affine::IDENTITY },
            });
        }
        area.contains(at).then_some(Gesture::Move { start: at, by: Affine::IDENTITY })
    }

    /// Begins to draw a lasso.
    pub(super) fn start_lasso(&self, at: Point) -> Gesture {
        self.clear_selection();
        match self.layout().page_at(at) {
            Some(page) => Gesture::Lasso { page, path: vec![at] },
            None => Gesture::Idle,
        }
    }

    /// From a change on the canvas to the same change on the page.
    pub(super) fn on_selected_page(&self, change: Affine) -> Affine {
        let Some(page) = self.imp().selection.borrow().as_ref().map(|s| s.page) else { return Affine::IDENTITY };
        let there = page_to_area(&self.pdf().pages()[page], self.layout().pages[page]);
        there.inverse() * change * there
    }

    pub(super) fn finish_transform(&self, by: Affine) {
        if by != Affine::IDENTITY {
            self.imp().guides.borrow_mut().clear();
            self.change_selected(|c| Some(c.transformed(by)));
        } else if let Some(page) = self.imp().selection.borrow().as_ref().map(|s| s.page) {
            self.imp().guides.borrow_mut().clear();
            // Put back what was taken off the page while it moved.
            self.imp().pages.borrow_mut()[page].ink = None;
            self.queue_draw();
        }
    }

    /// Selects what the lasso went around. A tap takes the stroke under it.
    pub(super) fn finish_lasso(&self, page: usize, path: &[Point]) {
        let layout = self.layout();
        let to_page = page_to_area(&self.pdf().pages()[page], layout.pages[page]).inverse();
        let size = path.iter().fold(Rect::from_points(path[0], path[0]), |r, p| r.union_pt(*p)).size();
        let layer = self.imp().layer.borrow();
        let ids = if size.max_side() < 5.0 {
            let radius = 6.0 / self.imp().scale.get();
            layer.on_page(page).filter(|a| a.content.touches(to_page * path[0], radius)).last().map(|a| a.id).into_iter().collect()
        } else {
            let mut lasso = BezPath::new();
            lasso.move_to(to_page * path[0]);
            path[1..].iter().for_each(|p| lasso.line_to(to_page * *p));
            lasso.close_path();
            layer.on_page(page).filter(|a| a.content.is_inside(&lasso)).map(|a| a.id).collect()
        };
        drop(layer);
        self.select(page, ids);
    }

    /// The lasso, and the frame around the selected ink.
    pub(super) fn draw_selection(&self, snapshot: &gtk::Snapshot, gesture: &Gesture, view: Rect) {
        let context = |area: Rect| {
            let cr = snapshot.append_cairo(&super::to_graphene(area.inflate(12.0, 12.0).intersect(view)));
            cr.set_source_rgb(BLUE.0, BLUE.1, BLUE.2);
            cr.set_line_width(1.5);
            cr
        };
        if let Gesture::Lasso { path, .. } = gesture {
            let cr = context(path.iter().fold(Rect::from_points(path[0], path[0]), |r, p| r.union_pt(*p)));
            path.iter().for_each(|p| cr.line_to(p.x, p.y));
            cr.set_dash(&[6.0, 4.0], 0.0);
            let _ = cr.stroke_preserve();
            cr.set_source_rgba(BLUE.0, BLUE.1, BLUE.2, 0.08);
            let _ = cr.fill();
        }
        // A line has its two ends to hold on to, and no frame.
        if let Some((page, line, _)) = self.line_ends() {
            let there = self.to_user(page).inverse();
            let ends = match gesture {
                Gesture::Attach { line, first, at, .. } => {
                    if *first {
                        [*at, there * line.to.at]
                    } else {
                        [there * line.from.at, *at]
                    }
                }
                _ => [there * line.from.at, there * line.to.at],
            };
            for end in ends {
                let cr = context(Rect::from_center_size(end, (2.0 * HANDLE, 2.0 * HANDLE)));
                cr.arc(end.x, end.y, HANDLE + 1.0, 0.0, std::f64::consts::TAU);
                let _ = cr.fill_preserve();
                cr.set_source_rgb(1.0, 1.0, 1.0);
                let _ = cr.stroke();
            }
            return;
        }
        let Some(mut area) = self.selected_area() else { return };
        match gesture {
            Gesture::Move { by, .. } | Gesture::Resize { by, .. } => area = by.transform_rect_bbox(area),
            Gesture::Stretch { page, node, .. } => {
                let there = page_to_area(&self.pdf().pages()[*page], self.layout().pages[*page]);
                area = there.transform_rect_bbox(kurbo::Shape::bounding_box(&node.outline())).inflate(MARGIN, MARGIN);
            }
            _ => {}
        }
        let cr = context(area);
        cr.rectangle(area.x0, area.y0, area.width(), area.height());
        cr.set_dash(&[5.0, 4.0], 0.0);
        let _ = cr.stroke();
        cr.set_dash(&[], 0.0);
        cr.arc(area.x1, area.y1, HANDLE, 0.0, std::f64::consts::TAU);
        let _ = cr.fill_preserve();
        cr.set_source_rgb(1.0, 1.0, 1.0);
        cr.set_operator(cairo::Operator::Over);
        let _ = cr.stroke();
        drop(cr);
        self.draw_guides(snapshot, matches!(gesture, Gesture::Idle));
    }
}

/// How a corner that was dragged scales everything, in proportion.
pub fn resize(anchor: Point, start: Point, to: Point) -> Affine {
    let (before, after): (Vec2, Vec2) = (start - anchor, to - anchor);
    let scale = (after.dot(before) / before.hypot2()).clamp(0.05, 20.0);
    Affine::translate(anchor.to_vec2()) * Affine::scale(scale) * Affine::translate(-anchor.to_vec2())
}
