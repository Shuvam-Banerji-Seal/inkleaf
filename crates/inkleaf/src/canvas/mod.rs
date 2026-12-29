//! The widget that shows an open PDF and takes ink.

mod diagram;
mod ink;
mod input;
mod select;

pub use ink::{paint_all, to_cairo};

use crate::{
    layout::{BOTTOM, Layout, MARGIN, TOP},
    tools::Tools,
    worker::{self, Job},
};
use adw::prelude::*;
use gtk::{gdk, glib, graphene, gsk, subclass::prelude::*};
use ink::PageInk;
use inkleaf_core::{Annotation, AnnotationLayer, Content, Paper, Revision, Sheet};
use inkleaf_pdf::{PageImage, PageInfo, PdfFile, PlacedInk};
use input::Gesture;
use kurbo::{Affine, Point, Rect, Size};
use select::Selection;
use std::{cell::Cell, rc::Rc, sync::Arc};

/// Pixels per point at 100 %.
const FULL_SIZE: f64 = 96.0 / 72.0;
const MIN_SCALE: f64 = 0.15 * FULL_SIZE;
const MAX_SCALE: f64 = 6.0 * FULL_SIZE;
/// Pages next to the visible ones that stay in memory.
const KEEP: usize = 2;
pub const THUMBNAIL_WIDTH: f64 = 132.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Fit {
    #[default]
    Width,
    Page,
    /// The zoom was chosen by hand.
    Off,
}

#[derive(Default)]
struct PageCache {
    /// The page without new ink, and the scale it was drawn for. No texture
    /// means that it could not be drawn.
    base: Option<(f64, Option<gdk::Texture>)>,
    ink: Option<PageInk>,
}

/// Ink that was erased a moment ago.
struct Fade {
    page: usize,
    contents: Vec<Content>,
    opacity: Rc<Cell<f64>>,
}

mod imp {
    use super::*;
    use crate::tools::Tool;
    use glib::subclass::Signal;
    use std::cell::{OnceCell, RefCell};
    use std::collections::{BTreeSet, HashMap};
    use std::sync::{OnceLock, mpsc};

    #[derive(Default)]
    pub struct Canvas {
        pub(super) pdf: RefCell<Option<Arc<PdfFile>>>,
        /// The one that is on disk. Adding a page makes a new one.
        pub(super) saved_pdf: RefCell<Option<Arc<PdfFile>>>,
        pub(super) tools: OnceCell<Rc<Tools>>,
        pub(super) jobs: RefCell<Option<mpsc::Sender<Job>>>,
        /// One job at a time, so that the next one is always for what is
        /// visible by then.
        pub(super) busy: Cell<bool>,
        pub(super) layer: RefCell<AnnotationLayer>,
        pub(super) pages: RefCell<Vec<PageCache>>,
        pub(super) thumbnails: RefCell<HashMap<usize, Option<gdk::Texture>>>,
        pub(super) wanted_thumbnails: RefCell<BTreeSet<usize>>,
        /// In pixels per point.
        pub(super) scale: Cell<f64>,
        pub(super) fit: Cell<Fit>,
        pub(super) scrolling: OnceCell<(gtk::Adjustment, gtk::Adjustment)>,
        pub(super) gesture: RefCell<Gesture>,
        /// Where the pen or mouse is, while it is over the canvas.
        pub(super) pointer: Cell<Option<Point>>,
        pub(super) selection: RefCell<Option<Selection>>,
        pub(super) fading: RefCell<Vec<Fade>>,
        /// Set while the zoom changes. Pages are stretched until it is done.
        pub(super) zooming: Cell<bool>,
        pub(super) animations: RefCell<[Option<adw::TimedAnimation>; 2]>,
        /// The page to begin with, once the window has its size.
        pub(super) start_page: Cell<usize>,
        /// What a notebook is printed on, and every page that came from here.
        pub(super) notebook: Cell<Option<Paper>>,
        pub(super) prints: RefCell<Vec<Option<Paper>>>,
        /// Where things are in line while they move.
        pub(super) guides: RefCell<Vec<kurbo::Line>>,
        /// The node that a line would attach to right now.
        pub(super) target: Cell<Option<Rect>>,
        /// Set while the text of a node or line is typed.
        pub(super) labelling: Cell<bool>,
        pub(super) last_tap: Cell<Option<(std::time::Instant, Point)>>,
        pub(super) space_held: Cell<bool>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Canvas {
        const NAME: &'static str = "InkleafCanvas";
        type Type = super::Canvas;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for Canvas {
        fn signals() -> &'static [Signal] {
            static SIGNALS: OnceLock<Vec<Signal>> = OnceLock::new();
            SIGNALS.get_or_init(|| {
                vec![
                    // The zoom or the page in view.
                    Signal::builder("view-changed").build(),
                    Signal::builder("selection-changed").build(),
                    // Text should be typed now, or not any more.
                    Signal::builder("label").param_types([bool::static_type()]).build(),
                    // The annotations of a page.
                    Signal::builder("edited").param_types([u32::static_type()]).build(),
                    Signal::builder("thumbnail-changed").param_types([u32::static_type()]).build(),
                ]
            })
        }
    }

    impl WidgetImpl for Canvas {
        fn measure(&self, orientation: gtk::Orientation, _for_size: i32) -> (i32, i32, i32, i32) {
            let size = self.obj().layout_for(self.scale.get(), 0.0).size;
            let length = if orientation == gtk::Orientation::Horizontal { size.width } else { size.height };
            (length.ceil() as i32, length.ceil() as i32, -1, -1)
        }

        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let canvas = self.obj();
            let layout = canvas.layout();
            let view = canvas.view();
            let visible = layout.visible(view.y0, view.y1);
            let scale = canvas.device_scale();
            let layer = self.layer.borrow();
            let gesture = self.gesture.borrow();
            let selection = self.selection.borrow();
            let moving = match &*gesture {
                Gesture::Move { by, .. } | Gesture::Resize { by, .. } => {
                    let by = canvas.on_selected_page(*by);
                    Some(canvas.preview(|c| c.transformed(by)))
                }
                Gesture::Stretch { node, .. } => Some(canvas.preview(|_| Content::Node(node.clone()))),
                Gesture::Attach { page, line, first, at } => {
                    let line = canvas.attached(*page, line, *first, *at);
                    Some(canvas.preview(|_| Content::Connector(line.clone())))
                }
                _ => None,
            };
            // What moves, and the lines that follow, are drawn on their own.
            let hidden: Vec<_> = match (&moving, &*selection) {
                (Some(_), Some(s)) => s.ids.iter().copied().chain(layer.attached(&s.ids)).collect(),
                _ => vec![],
            };
            let mut pages = self.pages.borrow_mut();
            let pdf = canvas.pdf();

            for index in visible.clone() {
                let (info, area) = (&pdf.pages()[index], layout.pages[index]);
                let cache = &mut pages[index];
                if cache.ink.as_ref().is_none_or(|ink| ink.scale != scale && !self.zooming.get()) {
                    let contents = layer.on_page(index).filter(|a| !hidden.contains(&a.id)).map(|a| &a.content);
                    cache.ink = Some(PageInk::new(info, scale, contents));
                }
                let here = selection.as_ref().is_some_and(|s| s.page == index);
                let live = match (&*gesture, &moving) {
                    (Gesture::Draw(d), _) if d.page == index => canvas.with_mirrors(index, &d.stroke),
                    (Gesture::Shape { page, stroke, .. }, _) if *page == index => canvas.with_mirrors(index, stroke),
                    (Gesture::Place { page, node, .. }, _) if *page == index => vec![Content::Node(node.clone())],
                    (Gesture::Link { page, from, start, at, next }, _) if *page == index => {
                        canvas.linked(index, *from, *start, *at, next.as_ref())
                    }

                    (_, Some(moving)) if here => moving.clone(),
                    _ => vec![],
                };
                draw_page(snapshot, info, area, cache, &live);
                for fade in self.fading.borrow().iter().filter(|f| f.page == index) {
                    snapshot.push_opacity(fade.opacity.get());
                    draw_contents(snapshot, info, area, area, fade.contents.iter());
                    snapshot.pop();
                }
            }
            canvas.draw_target(snapshot);
            canvas.draw_selection(snapshot, &gesture, view);
            if let Some(at) = self.pointer.get().filter(|_| canvas.tools().active() == Tool::Eraser) {
                draw_ring(snapshot, at, canvas.tools().eraser_radius.get());
            }

            let keep = visible.start.saturating_sub(KEEP)..visible.end + KEEP;
            for (index, cache) in pages.iter_mut().enumerate() {
                if !keep.contains(&index) {
                    *cache = PageCache::default();
                }
            }
            drop(pages);
            canvas.request_next();
        }
    }
}

glib::wrapper! {
    pub struct Canvas(ObjectSubclass<imp::Canvas>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Canvas {
    pub fn new(pdf: Arc<PdfFile>, ink: PlacedInk, tools: Rc<Tools>) -> Self {
        let canvas: Self = glib::Object::builder().property("focusable", true).build();
        let imp = canvas.imp();
        imp.scale.set(FULL_SIZE);
        imp.layer.replace(AnnotationLayer::with(ink));
        // The cell is empty, because the object is new.
        let _ = imp.tools.set(tools);
        imp.saved_pdf.replace(Some(pdf.clone()));
        canvas.use_pdf(pdf);
        canvas.connect_input();
        canvas.update_cursor();
        canvas
    }

    /// Shows a PDF that has the pages of the one before, and maybe more.
    fn use_pdf(&self, pdf: Arc<PdfFile>) {
        let imp = self.imp();
        let (jobs, results) = worker::start(pdf.clone());
        imp.pages.borrow_mut().resize_with(pdf.pages().len(), PageCache::default);
        imp.pdf.replace(Some(pdf));
        // Ends the thread for the PDF before.
        imp.jobs.replace(Some(jobs));
        imp.busy.set(false);
        let weak = self.downgrade();
        glib::spawn_future_local(async move {
            while let Ok((job, image)) = results.recv().await {
                let Some(canvas) = weak.upgrade() else { break };
                canvas.take_result(job, image);
            }
        });
    }

    /// Goes on with a PDF that has one more page at its end, on this paper.
    pub fn extend(&self, pdf: Arc<PdfFile>, paper: Paper, show: bool) {
        self.imp().prints.borrow_mut().push(Some(paper));
        self.use_pdf(pdf);
        let view = self.view();
        self.place(view.origin(), self.layout_for(self.imp().scale.get(), view.width()).size);
        if show {
            self.go_to(self.pdf().pages().len() - 1);
        }
    }

    /// Where to begin when the canvas is first shown.
    pub fn start_at(&self, page: usize) {
        self.imp().start_page.set(page.min(self.pdf().pages().len() - 1));
    }

    /// The paper of a notebook. Other PDFs have none.
    pub fn notebook(&self) -> Option<Paper> {
        self.imp().notebook.get()
    }

    /// What the notebook and each of its pages were printed on.
    pub fn set_prints(&self, notebook: Option<Paper>, pages: Vec<Option<Paper>>) {
        self.imp().notebook.set(notebook);
        self.imp().prints.replace(pages);
    }

    /// The paper that a page shows now, if it has any.
    pub fn paper_of(&self, page: usize) -> Option<Paper> {
        let put = self.imp().layer.borrow().sheet(page).map(|s| s.paper);
        put.or_else(|| self.imp().prints.borrow().get(page).copied().flatten())
    }

    /// Changes the paper of pages, or gives them back what they had at first.
    pub fn set_paper(&self, pages: std::ops::Range<usize>, paper: Option<Paper>) {
        let pdf = self.pdf();
        let sheets = pages.clone().map(|page| {
            let info = &pdf.pages()[page];
            let print = self.imp().prints.borrow().get(page).copied().flatten();
            // From the page with y pointing up to the page as it is shown.
            let upright = Affine::new([1.0, 0.0, 0.0, -1.0, 0.0, info.size.height]);
            let sheet = |paper| Sheet { paper, size: info.size, place: info.to_view.inverse() * upright, covers: print.is_some() };
            (page, paper.filter(|p| Some(*p) != print).map(sheet))
        });
        let sheets = sheets.collect();
        self.imp().layer.borrow_mut().set_sheets(sheets);
        self.all_edited(&pages.collect::<Vec<_>>());
    }

    /// Puts the canvas into a scrolled window, which it needs to know about to
    /// draw only what is visible.
    pub fn scroller(&self) -> gtk::ScrolledWindow {
        // Without this, clicking the canvas would scroll to its top.
        let viewport = gtk::Viewport::builder().scroll_to_focus(false).child(self).build();
        let scroller = gtk::ScrolledWindow::builder().child(&viewport).hexpand(true).vexpand(true).build();
        let (h, v) = (scroller.hadjustment(), scroller.vadjustment());
        for adjustment in [&h, &v] {
            adjustment.connect_value_changed(glib::clone!(
                #[weak(rename_to = canvas)]
                self,
                move |_| {
                    canvas.queue_draw();
                    canvas.emit_by_name::<()>("view-changed", &[]);
                }
            ));
            adjustment.connect_page_size_notify(glib::clone!(
                #[weak(rename_to = canvas)]
                self,
                move |_| {
                    // This runs in the middle of laying out the window.
                    glib::idle_add_local_once(glib::clone!(
                        #[weak]
                        canvas,
                        move || canvas.apply_fit()
                    ));
                }
            ));
        }
        let _ = self.imp().scrolling.set((h, v));
        scroller
    }

    pub fn pdf(&self) -> Arc<PdfFile> {
        self.imp().pdf.borrow().clone().expect("set in new()")
    }

    fn tools(&self) -> &Tools {
        self.imp().tools.get().expect("set in new()")
    }

    // Annotations

    pub fn annotations(&self) -> Vec<Annotation> {
        self.imp().layer.borrow().iter().cloned().collect()
    }

    pub fn revision(&self) -> Revision {
        self.imp().layer.borrow().revision()
    }

    pub fn mark_saved(&self, pdf: Arc<PdfFile>, revision: Revision) {
        self.imp().saved_pdf.replace(Some(pdf));
        self.imp().layer.borrow_mut().mark_saved(revision);
    }

    pub fn is_dirty(&self) -> bool {
        let same_pages = self.imp().saved_pdf.borrow().as_ref().is_some_and(|saved| Arc::ptr_eq(saved, &self.pdf()));
        !same_pages || self.imp().layer.borrow().is_dirty()
    }

    pub fn can_undo(&self) -> bool {
        self.imp().layer.borrow().can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.imp().layer.borrow().can_redo()
    }

    pub fn undo(&self) {
        let pages = self.imp().layer.borrow_mut().undo();
        self.show_change(&pages);
    }

    pub fn redo(&self) {
        let pages = self.imp().layer.borrow_mut().redo();
        self.show_change(&pages);
    }

    /// Makes sure that you see what was undone.
    fn show_change(&self, pages: &[usize]) {
        self.all_edited(pages);
        if self.selected().is_empty() {
            self.clear_selection();
        }
        let view = self.view();
        let visible = self.layout().visible(view.y0, view.y1);
        if let Some(first) = pages.first()
            && !pages.iter().any(|p| visible.contains(p))
        {
            self.go_to(*first);
        }
    }

    fn edited(&self, page: usize) {
        self.all_edited(&[page]);
    }

    fn all_edited(&self, pages: &[usize]) {
        let Some(first) = pages.first() else { return };
        for page in pages {
            self.imp().pages.borrow_mut()[*page].ink = None;
        }
        self.queue_draw();
        for page in &pages[1..] {
            self.emit_by_name::<()>("thumbnail-changed", &[&(*page as u32)]);
        }
        self.emit_by_name::<()>("edited", &[&(*first as u32)]);
    }

    fn add_contents(&self, page: usize, mut contents: Vec<Content>) {
        contents.retain(|c| !matches!(c, Content::Ink(s) if s.points().is_empty()));
        if contents.is_empty() {
            return;
        }
        if let Some(ink) = &mut self.imp().pages.borrow_mut()[page].ink {
            contents.iter().for_each(|c| ink.add(&self.pdf().pages()[page], c));
        }
        self.imp().layer.borrow_mut().add_all(page, contents);
        self.queue_draw();
        self.emit_by_name::<()>("edited", &[&(page as u32)]);
    }

    pub fn has_ink(&self, page: usize) -> bool {
        self.imp().layer.borrow().on_page(page).any(|a| a.content.level() > 0)
    }

    /// Lets ink that is gone already disappear softly.
    fn fade(&self, page: usize, contents: Vec<Content>) {
        if contents.is_empty() {
            return;
        }
        let opacity = Rc::new(Cell::new(1.0));
        self.imp().fading.borrow_mut().push(Fade { page, contents, opacity: opacity.clone() });
        let target = adw::CallbackAnimationTarget::new(glib::clone!(
            #[weak(rename_to = canvas)]
            self,
            #[strong]
            opacity,
            move |now| {
                opacity.set(now);
                canvas.queue_draw();
            }
        ));
        let animation = adw::TimedAnimation::new(self, 1.0, 0.0, 180, target);
        animation.connect_done(glib::clone!(
            #[weak(rename_to = canvas)]
            self,
            move |_| canvas.imp().fading.borrow_mut().retain(|f| !Rc::ptr_eq(&f.opacity, &opacity))
        ));
        animation.play();
    }

    // What is in view

    fn layout_for(&self, scale: f64, width: f64) -> Layout {
        Layout::new(self.pdf().pages().iter().map(|p| p.size), scale, width)
    }

    fn layout(&self) -> Layout {
        self.layout_for(self.imp().scale.get(), self.width().into())
    }

    /// The part of the canvas that is scrolled into view.
    fn view(&self) -> Rect {
        let Some((h, v)) = self.imp().scrolling.get() else { return Rect::ZERO };
        Rect::from_origin_size((h.value(), v.value()), (h.page_size(), v.page_size()))
    }

    /// In screen pixels per point, so including the density of the screen.
    fn device_scale(&self) -> f64 {
        let density = self.native().and_then(|n| n.surface()).map_or(1.0, |s| s.scale());
        self.imp().scale.get() * density
    }

    pub fn current_page(&self) -> usize {
        let view = self.view();
        self.layout().nearest(view.y0 + view.height() / 3.0)
    }

    pub fn go_to(&self, page: usize) {
        let layout = self.layout();
        let (Some(rect), Some((_, v))) = (layout.pages.get(page), self.imp().scrolling.get()) else { return };
        let target = adw::PropertyAnimationTarget::new(v, "value");
        self.animate(0, adw::TimedAnimation::new(self, v.value(), rect.y0 - TOP, 240, target));
    }

    /// Plays an animation. The one before of its kind jumps to its end first,
    /// so that quick steps add up.
    fn animate(&self, kind: usize, animation: adw::TimedAnimation) {
        let before = self.imp().animations.borrow_mut()[kind].replace(animation.clone());
        if let Some(before) = before {
            before.skip();
        }
        animation.play();
    }

    /// 1 is 100 %.
    pub fn zoom(&self) -> f64 {
        self.imp().scale.get() / FULL_SIZE
    }

    pub fn set_zoom(&self, zoom: f64) {
        let imp = self.imp();
        imp.fit.set(Fit::Off);
        let to = (zoom * FULL_SIZE).clamp(MIN_SCALE, MAX_SCALE);
        let from = imp.scale.get();
        let target = adw::CallbackAnimationTarget::new(glib::clone!(
            #[weak(rename_to = canvas)]
            self,
            move |t| canvas.set_scale(from * (to / from).powf(t), canvas.view().center())
        ));
        let animation = adw::TimedAnimation::new(self, 0.0, 1.0, 180, target);
        animation.connect_done(glib::clone!(
            #[weak(rename_to = canvas)]
            self,
            move |_| {
                // Now it is worth drawing the pages at the new size.
                canvas.imp().zooming.set(false);
                canvas.queue_draw();
            }
        ));
        self.animate(1, animation);
        imp.zooming.set(imp.scale.get() != to);
    }

    /// Finishes a running zoom, so that the next one starts where it ends.
    pub fn zoom_by(&self, factor: f64) {
        let running = self.imp().animations.borrow_mut()[1].take();
        if let Some(running) = running {
            running.skip();
        }
        self.set_zoom(self.zoom() * factor);
    }

    pub fn fit(&self) -> Fit {
        self.imp().fit.get()
    }

    pub fn set_fit(&self, fit: Fit) {
        self.imp().fit.set(fit);
        let page = self.current_page();
        self.apply_fit();
        if fit == Fit::Page {
            self.go_to(page);
        }
        self.emit_by_name::<()>("view-changed", &[]);
    }

    fn apply_fit(&self) {
        let view = self.view().size();
        let pdf = self.pdf();
        let pages = pdf.pages();
        let across = (view.width - 2.0 * MARGIN) / pages.iter().map(|p| p.size.width).fold(1.0, f64::max);
        let scale = match self.imp().fit.get() {
            Fit::Off => return,
            Fit::Width => across,
            Fit::Page => across.min((view.height - TOP - BOTTOM) / pages[self.current_page()].size.height),
        };
        if view.width > 2.0 * MARGIN && (scale - self.imp().scale.get()).abs() > 1e-6 {
            self.set_scale(scale, self.view().origin());
        }
        let start = self.imp().start_page.take();
        if let Some(rect) = self.layout_for(self.imp().scale.get(), view.width).pages.get(start).filter(|_| start > 0) {
            let size = self.layout_for(self.imp().scale.get(), view.width).size;
            self.place(Point::new(self.view().x0, rect.y0 - TOP), size);
        }
    }

    /// Zooms while the page stays put under `anchor`, a position on the canvas.
    fn set_scale(&self, scale: f64, anchor: Point) {
        let imp = self.imp();
        let (scale, old_scale) = (scale.clamp(MIN_SCALE, MAX_SCALE), imp.scale.get());
        let (view, old) = (self.view(), self.layout());
        let page = old.nearest(anchor.y);
        // Only pages get larger, not the space around them.
        let area = old.pages[page];
        let inside = Point::new(anchor.x.clamp(area.x0, area.x1), anchor.y.clamp(area.y0, area.y1));
        let on_page = (inside - area.origin()) / old_scale;

        imp.scale.set(scale);
        let new = self.layout_for(scale, view.width());
        let target = new.pages[page].origin() + on_page * scale + (anchor - inside) - (anchor - view.origin());
        self.place(target, new.size);
    }

    /// Scrolls to a position on a canvas that is about to have this size.
    fn place(&self, at: Point, size: Size) {
        let Some((h, v)) = self.imp().scrolling.get() else { return };
        // The scrolled window learns the new size only later, and would hold
        // the position back until then.
        for (a, value, length) in [(h, at.x, size.width), (v, at.y, size.height)] {
            a.configure(value, 0.0, length.max(a.page_size()), a.step_increment(), a.page_increment(), a.page_size());
        }
        self.queue_resize();
        self.queue_draw();
        self.emit_by_name::<()>("view-changed", &[]);
    }

    pub fn update_cursor(&self) {
        self.set_cursor_from_name(Some(if self.imp().space_held.get() { "grab" } else { self.tools().cursor() }));
    }

    // Images of pages

    fn request_next(&self) {
        let imp = self.imp();
        if imp.busy.get() || imp.zooming.get() {
            return;
        }
        let (view, scale) = (self.view(), self.device_scale());
        let visible = self.layout().visible(view.y0, view.y1);
        // Then the next page, since that is where reading goes.
        let ahead = (visible.end < self.pdf().pages().len() && !visible.is_empty()).then_some(visible.end);
        let page = visible.chain(ahead).find(|i| !matches!(imp.pages.borrow()[*i].base, Some((s, _)) if s == scale));
        let job = match page {
            Some(page) => Job { page, scale, thumbnail: false },
            None => {
                let Some(page) = imp.wanted_thumbnails.borrow_mut().pop_first() else { return };
                Job { page, scale: self.thumbnail_scale(page), thumbnail: true }
            }
        };
        imp.busy.set(imp.jobs.borrow().as_ref().is_some_and(|jobs| jobs.send(job).is_ok()));
    }

    fn take_result(&self, job: Job, image: Option<PageImage>) {
        let imp = self.imp();
        imp.busy.set(false);
        let texture = image.map(|i| {
            let (width, height, stride) = (i.width as i32, i.height as i32, i.width as usize * 4);
            let bytes = glib::Bytes::from_owned(i.rgba);
            gdk::MemoryTexture::new(width, height, gdk::MemoryFormat::R8g8b8a8Premultiplied, &bytes, stride).upcast::<gdk::Texture>()
        });
        if job.thumbnail {
            imp.thumbnails.borrow_mut().insert(job.page, texture);
            self.emit_by_name::<()>("thumbnail-changed", &[&(job.page as u32)]);
        } else {
            imp.pages.borrow_mut()[job.page].base = Some((job.scale, texture));
            self.queue_draw();
        }
        self.request_next();
    }

    fn thumbnail_scale(&self, page: usize) -> f64 {
        let density = self.device_scale() / self.imp().scale.get();
        THUMBNAIL_WIDTH / self.pdf().pages()[page].size.width * density
    }

    /// A small picture of a page with its ink. If there is none yet, it gets
    /// drawn and `thumbnail-changed` follows.
    pub fn thumbnail(&self, page: usize) -> Option<gdk::Paintable> {
        let imp = self.imp();
        let pdf = self.pdf();
        let info = &pdf.pages()[page];
        let size = info.size * (THUMBNAIL_WIDTH / info.size.width);
        let base = imp.thumbnails.borrow().get(&page).cloned();
        if base.is_none() {
            imp.wanted_thumbnails.borrow_mut().insert(page);
            self.request_next();
        }
        let snapshot = gtk::Snapshot::new();
        let layer = imp.layer.borrow();
        let area = Rect::from_origin_size(Point::ORIGIN, size);
        let level = |level| layer.on_page(page).map(|a| &a.content).filter(move |c| c.level() == level);
        let sheet = layer.sheet(page);
        snapshot.push_blend(gsk::BlendMode::Multiply);
        draw_backdrop(&snapshot, area, base.flatten().as_ref(), sheet, || {
            if let Some(sheet) = sheet {
                ink::paint_sheet(&snapshot.append_cairo(&to_graphene(area)), page_to_area(info, area), sheet);
            }
        });
        snapshot.pop();
        draw_contents(&snapshot, info, area, area, level(1));
        snapshot.pop();
        draw_contents(&snapshot, info, area, area, level(2));
        snapshot.to_paintable(Some(&graphene::Size::new(size.width as f32, size.height as f32)))
    }
}

fn to_graphene(r: Rect) -> graphene::Rect {
    graphene::Rect::new(r.x0 as f32, r.y0 as f32, r.width() as f32, r.height() as f32)
}

fn draw_paper(snapshot: &gtk::Snapshot, area: Rect, base: Option<&gdk::Texture>) {
    let area = to_graphene(area);
    snapshot.append_color(&gdk::RGBA::WHITE, &area);
    if let Some(texture) = base {
        snapshot.append_texture(texture, &area);
    }
}

/// From PDF user space to where a page is drawn.
fn page_to_area(info: &PageInfo, area: Rect) -> Affine {
    Affine::translate(area.origin().to_vec2()) * Affine::scale(area.width() / info.size.width) * info.to_view
}

fn draw_contents<'a>(snapshot: &gtk::Snapshot, info: &PageInfo, area: Rect, clip: Rect, contents: impl Iterator<Item = &'a Content>) {
    let mut contents = contents.peekable();
    let clip = clip.intersect(area);
    if contents.peek().is_some() && !clip.is_zero_area() {
        ink::paint_all(&snapshot.append_cairo(&to_graphene(clip)), page_to_area(info, area), contents);
    }
}

/// The page, with paper that was put on it later. `draw_sheet` draws that
/// paper by itself. The same as `Sheet::paints` does in files.
fn draw_backdrop(snapshot: &gtk::Snapshot, area: Rect, base: Option<&gdk::Texture>, sheet: Option<&Sheet>, draw_sheet: impl FnOnce()) {
    match sheet {
        None => draw_paper(snapshot, area, base),
        Some(sheet) if sheet.covers => draw_sheet(),
        Some(sheet) if sheet.is_dark() => {
            snapshot.push_blend(gsk::BlendMode::Screen);
            // White turns every colour into its opposite.
            snapshot.push_blend(gsk::BlendMode::Difference);
            draw_paper(snapshot, area, base);
            snapshot.pop();
            snapshot.append_color(&gdk::RGBA::WHITE, &to_graphene(area));
            snapshot.pop();
            snapshot.pop();
            draw_sheet();
            snapshot.pop();
        }
        Some(_) => {
            snapshot.push_blend(gsk::BlendMode::Multiply);
            draw_paper(snapshot, area, base);
            snapshot.pop();
            draw_sheet();
            snapshot.pop();
        }
    }
}

/// A ring as large as the eraser, clear on any paper.
fn draw_ring(snapshot: &gtk::Snapshot, at: Point, radius: f64) {
    let cr = snapshot.append_cairo(&to_graphene(Rect::from_center_size(at, (2.0 * radius + 4.0, 2.0 * radius + 4.0))));
    cr.arc(at.x, at.y, radius, 0.0, std::f64::consts::TAU);
    cr.set_source_rgba(1.0, 1.0, 1.0, 0.35);
    let _ = cr.fill_preserve();
    cr.set_line_width(1.5);
    cr.set_source_rgba(0.35, 0.35, 0.35, 0.9);
    let _ = cr.stroke();
}

/// Paper, then the marker multiplied with it, then the rest.
fn draw_page(snapshot: &gtk::Snapshot, info: &PageInfo, area: Rect, cache: &mut PageCache, live: &[Content]) {
    let base = cache.base.as_ref().and_then(|(_, texture)| texture.as_ref());
    let draw_live = |marker: bool| {
        let contents = live.iter().filter(|c| (c.level() == 1) == marker);
        if let Some(bounds) = contents.clone().filter_map(Content::bounds).reduce(|a, b| a.union(b)) {
            let bounds = page_to_area(info, area).transform_rect_bbox(bounds).inflate(1.0, 1.0);
            draw_contents(snapshot, info, area, bounds, contents);
        }
    };
    let picture = |picture: Option<&mut ink::Picture>| {
        if let Some(texture) = picture.and_then(|p| p.texture()) {
            snapshot.append_texture(texture, &to_graphene(area));
        }
    };
    let (mut paper, mut marker, mut rest) = match &mut cache.ink {
        Some(ink) => (ink.paper.as_mut(), ink.marker.as_mut(), ink.rest.as_mut()),
        None => (None, None, None),
    };
    let sheet = paper.as_ref().map(|(sheet, _)| sheet.clone());

    let blend = marker.is_some() || live.iter().any(|c| c.level() == 1);
    if blend {
        snapshot.push_blend(gsk::BlendMode::Multiply);
    }
    draw_backdrop(snapshot, area, base, sheet.as_ref(), || picture(paper.take().map(|(_, p)| p)));
    if blend {
        snapshot.pop();
        picture(marker.take());
        draw_live(true);
        snapshot.pop();
    }
    picture(rest.take());
    draw_live(false);
}

/// The size of a page on the screen, for a thumbnail that isn't drawn yet.
pub fn thumbnail_height(size: Size) -> f64 {
    THUMBNAIL_WIDTH * size.height / size.width
}
