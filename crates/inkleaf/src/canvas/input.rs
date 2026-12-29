//! Pen, mouse and keyboard on the canvas.

use super::{Canvas, page_to_area, select};
use crate::{
    layout::Layout,
    tools::{Eraser, Part, Tool},
};
use adw::prelude::*;
use gtk::{gdk, glib, glib::translate::IntoGlib, subclass::prelude::*};
use inkleaf_core::{Connector, Content, End, InkPoint, Node, Pattern, Shape, Smoother, Stroke, snap, tidy};
use kurbo::{Affine, Point, Vec2};
use std::{
    collections::BTreeSet,
    time::{Duration, Instant},
};

/// How long to hold the pen still to tidy a shape.
const HOLD: Duration = Duration::from_millis(450);
/// How far a pen may wander while it is held still, in pixels.
const STILL: f64 = 3.0;

pub struct Drawing {
    pub page: usize,
    pub stroke: Stroke,
    smoother: Smoother,
    /// The last point without smoothing, which is where the stroke ends.
    raw: InkPoint,
    rest: Point,
    hold: Option<glib::SourceId>,
    /// What the stroke became by holding still. It takes no more points then.
    clean: Option<Stroke>,
}

/// What the pen is doing while it is down.
#[derive(Default)]
pub enum Gesture {
    #[default]
    Idle,
    Draw(Box<Drawing>),
    Shape {
        page: usize,
        stroke: Stroke,
        shape: Shape,
        /// Where it started, on the page as it is shown.
        from: Point,
    },
    Erase {
        last: Point,
    },
    Pan {
        from: Point,
    },
    Lasso {
        page: usize,
        path: Vec<Point>,
    },
    Move {
        start: Point,
        by: Affine,
    },
    Resize {
        anchor: Point,
        start: Point,
        by: Affine,
    },
    /// Gives a node another size.
    Stretch {
        page: usize,
        anchor: Point,
        node: Node,
    },
    /// Draws a new node.
    Place {
        page: usize,
        start: Point,
        node: Node,
    },
    /// Draws a line, maybe from the arrow of a node, which can add another one.
    Link {
        page: usize,
        from: End,
        start: Point,
        at: Point,
        next: Option<(Node, Vec2)>,
    },
    /// Moves one end of a line, maybe to another node.
    Attach {
        page: usize,
        line: Connector,
        first: bool,
        at: Point,
    },
}

/// Two taps within this time and distance are a double tap.
const DOUBLE: (Duration, f64) = (Duration::from_millis(400), 12.0);

impl Canvas {
    pub(super) fn connect_input(&self) {
        // Pens and mice.
        let pen = gtk::GestureStylus::new();
        pen.set_stylus_only(false);
        pen.connect_down(glib::clone!(
            #[weak(rename_to = canvas)]
            self,
            move |g, x, y| canvas.pen_down(g, Point::new(x, y))
        ));
        pen.connect_motion(glib::clone!(
            #[weak(rename_to = canvas)]
            self,
            move |g, x, y| canvas.pen_moved(g, Point::new(x, y))
        ));
        pen.connect_up(glib::clone!(
            #[weak(rename_to = canvas)]
            self,
            move |_, _, _| canvas.pen_up()
        ));
        // Keeps what was drawn. Undo is one key away, but lost ink is lost.
        pen.connect_cancel(glib::clone!(
            #[weak(rename_to = canvas)]
            self,
            move |_, _| canvas.pen_up()
        ));
        self.add_controller(pen);

        let pointer = gtk::EventControllerMotion::new();
        pointer.connect_motion(glib::clone!(
            #[weak(rename_to = canvas)]
            self,
            move |_, x, y| {
                canvas.imp().pointer.set(Some(Point::new(x, y)));
                // The eraser shows a ring in its real size.
                if canvas.tools().active() == Tool::Eraser {
                    canvas.queue_draw();
                }
            }
        ));
        pointer.connect_leave(glib::clone!(
            #[weak(rename_to = canvas)]
            self,
            move |_| {
                canvas.imp().pointer.set(None);
                canvas.queue_draw();
            }
        ));
        self.add_controller(pointer);

        let wheel = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::VERTICAL);
        wheel.connect_scroll(glib::clone!(
            #[weak(rename_to = canvas)]
            self,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |g, _, steps| {
                if !g.current_event_state().contains(gdk::ModifierType::CONTROL_MASK) {
                    return glib::Propagation::Proceed;
                }
                let imp = canvas.imp();
                imp.fit.set(super::Fit::Off);
                let anchor = imp.pointer.get().unwrap_or(canvas.view().center());
                canvas.set_scale(imp.scale.get() * 1.15_f64.powf(-steps), anchor);
                glib::Propagation::Stop
            }
        ));
        self.add_controller(wheel);

        // Holding the space bar pans, whatever the tool.
        let keys = gtk::EventControllerKey::new();
        keys.connect_key_pressed(glib::clone!(
            #[weak(rename_to = canvas)]
            self,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, key, _, _| {
                if key != gdk::Key::space {
                    return glib::Propagation::Proceed;
                }
                canvas.hold_space(true);
                glib::Propagation::Stop
            }
        ));
        keys.connect_key_released(glib::clone!(
            #[weak(rename_to = canvas)]
            self,
            move |_, key, _, _| {
                if key == gdk::Key::space {
                    canvas.hold_space(false);
                }
            }
        ));
        self.add_controller(keys);
        // The release goes elsewhere if the focus moves while it is held.
        self.connect_has_focus_notify(|canvas| {
            if !canvas.has_focus() {
                canvas.hold_space(false);
            }
        });
    }

    fn hold_space(&self, held: bool) {
        if self.imp().space_held.replace(held) != held {
            self.update_cursor();
        }
    }

    fn pen_down(&self, g: &gtk::GestureStylus, at: Point) {
        // Fingers scroll, which the scrolled window takes care of. And the
        // buttons on a pen and a mouse arrive here too, but only the tip and
        // the left button draw.
        let touch = g.current_event_device().is_some_and(|d| d.source() == gdk::InputSource::Touchscreen);
        if touch || g.current_button() > gdk::BUTTON_PRIMARY {
            g.set_state(gtk::EventSequenceState::Denied);
            return;
        }
        let imp = self.imp();
        if imp.labelling.get() {
            self.emit_by_name::<()>("label", &[&false]);
        }
        self.grab_focus();
        let turned_over = g.device_tool().is_some_and(|t| t.tool_type() == gdk::DeviceToolType::Eraser);
        let tool = match self.tools().active() {
            _ if imp.space_held.get() => Tool::Pan,
            _ if turned_over => Tool::Eraser,
            tool => tool,
        };
        let layout = self.layout();
        let gesture = match tool {
            Tool::Pan => Gesture::Pan { from: at },
            Tool::Eraser => {
                // However long the sweep, undo takes it back in one step.
                imp.layer.borrow_mut().start_group();
                Gesture::Erase { last: at }
            }
            Tool::Select | Tool::Diagram => {
                let now = (Instant::now(), at);
                let before = imp.last_tap.replace(Some(now));
                let twice = before.is_some_and(|(time, place)| time.elapsed() < DOUBLE.0 && place.distance(at) < DOUBLE.1);
                if twice && self.label_text().is_some() {
                    g.set_state(gtk::EventSequenceState::Denied);
                    self.emit_by_name::<()>("label", &[&true]);
                    return;
                }
                match (self.start_on_diagram(at), tool, self.tools().part.get()) {
                    (Some(gesture), _, _) => gesture,
                    (None, Tool::Diagram, Part::Node(shape)) => {
                        let Some(page) = layout.page_at(at) else { return };
                        self.start_node(page, shape, at)
                    }
                    (None, Tool::Diagram, Part::Connector) => return,
                    _ => self.start_lasso(at),
                }
            }
            Tool::Pen | Tool::Marker => {
                let Some(page) = layout.page_at(at) else { return };
                let raw = InkPoint { pos: self.on_page(&layout, page, at), pressure: 0.0 };
                let (stroke, smoother) = (Stroke::new(self.tools().style()), Smoother::default());
                Gesture::Draw(Box::new(Drawing { page, stroke, smoother, raw, rest: at, hold: None, clean: None }))
            }
            Tool::Shape => {
                let Some(page) = layout.page_at(at) else { return };
                let from = self.snapped(page, self.on_sheet(&layout, page, at));
                Gesture::Shape { page, stroke: Stroke::new(self.tools().style()), shape: self.tools().shape(), from }
            }
        };
        if matches!(gesture, Gesture::Move { .. } | Gesture::Resize { .. } | Gesture::Stretch { .. } | Gesture::Attach { .. })
            && let Some(page) = imp.selection.borrow().as_ref().map(|s| s.page)
        {
            // Draw the page again without the ink that is about to move.
            imp.pages.borrow_mut()[page].ink = None;
        }
        imp.gesture.replace(gesture);
        self.pen_moved(g, at);
    }

    fn pen_moved(&self, g: &gtk::GestureStylus, at: Point) {
        let mut gesture = self.imp().gesture.borrow_mut();
        match &mut *gesture {
            Gesture::Idle => {}
            Gesture::Draw(drawing) => {
                if drawing.clean.is_none() {
                    self.add_points(g, drawing, at);
                }
            }
            Gesture::Shape { page, stroke, shape, from } => {
                let mut to = self.snapped(*page, self.on_sheet(&self.layout(), *page, at));
                if g.current_event_state().contains(gdk::ModifierType::SHIFT_MASK) {
                    to = shape.regular_end(*from, to);
                }
                let to_page = self.pdf().pages()[*page].to_view.inverse();
                *stroke = shape.stroke(stroke.style, to_page * *from, to_page * to);
                self.queue_draw();
            }
            Gesture::Erase { last } => {
                let from = std::mem::replace(last, at);
                drop(gesture);
                self.erase(from, at);
            }
            Gesture::Pan { from } => {
                let by = *from - at;
                drop(gesture);
                if let Some((h, v)) = self.imp().scrolling.get() {
                    h.set_value(h.value() + by.x);
                    v.set_value(v.value() + by.y);
                }
            }
            Gesture::Lasso { path, .. } => {
                if path.last().is_none_or(|last| last.distance(at) > 2.0) {
                    path.push(at);
                    self.queue_draw();
                }
            }
            Gesture::Move { start, by } => {
                *by = Affine::translate(self.lined_up(at - *start));
                self.queue_draw();
            }
            Gesture::Stretch { page, anchor, node } => {
                *node = self.stretched(*page, node, *anchor, at);
                self.queue_draw();
            }
            Gesture::Place { page, start, node } => {
                *node = self.stretched(*page, node, *start, at);
                self.queue_draw();
            }
            Gesture::Link { at: end, .. } | Gesture::Attach { at: end, .. } => {
                *end = at;
                self.queue_draw();
            }
            Gesture::Resize { anchor, start, by } => {
                *by = select::resize(*anchor, *start, at);
                self.queue_draw();
            }
        }
    }

    fn add_points(&self, g: &gtk::GestureStylus, drawing: &mut Drawing, at: Point) {
        let (layout, tools) = (self.layout(), self.tools());
        let (feel, page) = (tools.feel.get(), drawing.page);
        let reach = tools.steadiness().0 / self.imp().scale.get();
        let mut add = |pos: Point, pressure: f64| {
            drawing.raw = InkPoint { pos: self.on_page(&layout, page, pos), pressure };
            let point = drawing.smoother.next(drawing.raw.pos, pressure, reach);
            drawing.stroke.push(point.pos, point.pressure);
        };
        // GTK joins fast movements into one event and keeps the rest.
        for step in g.backlog().unwrap_or_default() {
            let axis = |a: gdk::AxisUse| step.axes()[a.into_glib() as usize];
            let pressure = if step.flags().contains(gdk::AxisFlags::PRESSURE) {
                feel.apply(axis(gdk::AxisUse::Pressure))
            } else {
                InkPoint::NO_PRESSURE
            };
            add(Point::new(axis(gdk::AxisUse::X), axis(gdk::AxisUse::Y)), pressure);
        }
        // A mouse may claim to have pressure and always report none.
        let pressure = g.device_tool().and_then(|_| g.axis(gdk::AxisUse::Pressure)).map_or(InkPoint::NO_PRESSURE, |p| feel.apply(p));
        add(at, pressure);

        if tools.tidy.get() && (drawing.hold.is_none() || drawing.rest.distance(at) > STILL) {
            drawing.rest = at;
            if let Some(hold) = drawing.hold.take() {
                hold.remove();
            }
            drawing.hold = Some(glib::timeout_add_local_once(
                HOLD,
                glib::clone!(
                    #[weak(rename_to = canvas)]
                    self,
                    move || canvas.held_still()
                ),
            ));
        }
        self.queue_draw();
    }

    /// Turns a rough shape into a clean one, if it looks like one.
    fn held_still(&self) {
        let mut gesture = self.imp().gesture.borrow_mut();
        let Gesture::Draw(drawing) = &mut *gesture else { return };
        // It has fired, so it must not be removed any more.
        drawing.hold = None;
        let Some(clean) = tidy(&drawing.stroke) else { return };
        drawing.clean = Some(clean.clone());
        let rough = drawing.stroke.clone();
        drop(gesture);
        let target = adw::CallbackAnimationTarget::new(glib::clone!(
            #[weak(rename_to = canvas)]
            self,
            move |t| {
                if let Gesture::Draw(drawing) = &mut *canvas.imp().gesture.borrow_mut()
                    && drawing.clean.is_some()
                {
                    drawing.stroke = if t < 1.0 { rough.morph(&clean, t) } else { clean.clone() };
                    canvas.queue_draw();
                }
            }
        ));
        adw::TimedAnimation::new(self, 0.0, 1.0, 160, target).play();
    }

    fn pen_up(&self) {
        match self.imp().gesture.take() {
            Gesture::Draw(mut drawing) => {
                if let Some(hold) = drawing.hold.take() {
                    hold.remove();
                }
                let stroke = drawing.clean.take().unwrap_or_else(|| {
                    // The line trails behind the pen a little, so catch up.
                    drawing.stroke.push(drawing.raw.pos, drawing.raw.pressure);
                    drawing.stroke.steadied(self.tools().steadiness().1)
                });
                self.add_contents(drawing.page, self.with_mirrors(drawing.page, &stroke.simplified()));
            }
            // A tap with a shape would leave a dot that nobody wants.
            Gesture::Shape { page, stroke, .. } if stroke.points().len() > 1 => self.add_contents(page, self.with_mirrors(page, &stroke)),
            Gesture::Shape { .. } => self.queue_draw(),
            Gesture::Erase { .. } => self.imp().layer.borrow_mut().end_group(),
            Gesture::Lasso { page, path } => self.finish_lasso(page, &path),
            Gesture::Move { by, .. } | Gesture::Resize { by, .. } => self.finish_transform(self.on_selected_page(by)),
            Gesture::Stretch { node, .. } => self.change_selected(|_| Some(Content::Node(node.clone()))),
            Gesture::Place { page, start, node } => self.finish_node(page, start, node),
            Gesture::Link { page, from, start, at, next } => self.finish_link(page, from, start, at, next),
            Gesture::Attach { page, line, first, at } => {
                let line = self.attached(page, &line, first, at);
                self.imp().target.set(None);
                self.change_selected(|_| Some(Content::Connector(line.clone())));
            }
            Gesture::Pan { .. } | Gesture::Idle => {}
        }
    }

    /// The stroke, and its reflections if symmetry is on.
    pub(super) fn with_mirrors(&self, page: usize, stroke: &Stroke) -> Vec<Content> {
        let info = self.pdf().pages()[page];
        let mirrors = self.tools().symmetry.get().mirrors(info.size);
        let reflect = |m: Affine| stroke.transformed(info.to_view.inverse() * m * info.to_view);
        std::iter::once(stroke.clone()).chain(mirrors.into_iter().map(reflect)).map(Content::Ink).collect()
    }

    /// From the canvas to the page as it is shown, stopping at its edge.
    fn on_sheet(&self, layout: &Layout, page: usize, at: Point) -> Point {
        let area = layout.pages[page];
        let at = Point::new(at.x.clamp(area.x0, area.x1), at.y.clamp(area.y0, area.y1));
        ((at - area.origin()) * (self.pdf().pages()[page].size.width / area.width())).to_point()
    }

    /// From the canvas to PDF user space, stopping at the edge of the page.
    fn on_page(&self, layout: &Layout, page: usize, at: Point) -> Point {
        let area = layout.pages[page];
        let at = Point::new(at.x.clamp(area.x0, area.x1), at.y.clamp(area.y0, area.y1));
        page_to_area(&self.pdf().pages()[page], area).inverse() * at
    }

    /// On the grid of the notebook's paper, or one of 5 mm.
    fn snapped(&self, page: usize, at: Point) -> Point {
        if !self.tools().snap.get() {
            return at;
        }
        let grid = self.paper_of(page).filter(|p| matches!(p.pattern, Pattern::Squared | Pattern::Dotted));
        snap(at, self.pdf().pages()[page].size, grid.map_or(5.0, |p| p.spacing))
    }

    /// The nearest place on the grid in PDF user space, if there is one.
    pub(super) fn snapped_user(&self, page: usize, at: Point) -> Point {
        let layout = self.layout();
        self.pdf().pages()[page].to_view.inverse() * self.snapped(page, self.on_sheet(&layout, page, at))
    }

    /// Erases along the way, so that quick movements skip nothing.
    fn erase(&self, from: Point, to: Point) {
        let (imp, layout) = (self.imp(), self.layout());
        let whole = self.tools().eraser() == Eraser::Strokes;
        let reach = self.tools().eraser_radius.get();
        let mut changed = BTreeSet::new();
        // Close enough together that no ink is left between two circles.
        let steps = (from.distance(to) / (reach / 2.0)).ceil().max(1.0) as usize;
        for step in 0..=steps {
            let at = from.lerp(to, step as f64 / steps as f64);
            let Some(page) = layout.page_at(at) else { continue };
            let (center, radius) = (self.on_page(&layout, page, at), reach / imp.scale.get());
            let mut layer = imp.layer.borrow_mut();
            let mut gone = Vec::new();
            if whole {
                let hit = |a: &&inkleaf_core::Annotation| a.content.touches(center, radius);
                let hit: Vec<_> = layer.on_page(page).filter(hit).map(|a| (a.id, a.content.clone())).collect();
                for (id, content) in hit {
                    layer.replace(id, vec![]);
                    gone.push(content);
                }
            } else {
                let cuts: Vec<_> = layer.on_page(page).filter_map(|a| Some((a.id, a.content.without(center, radius)?))).collect();
                for (id, rest) in cuts {
                    layer.replace(id, rest);
                    changed.insert(page);
                }
            }
            if !gone.is_empty() {
                changed.insert(page);
            }
            drop(layer);
            self.fade(page, gone);
        }
        for page in changed {
            self.edited(page);
        }
    }
}
