//! Page thumbnails, with ready-made pens and markers below them.

use crate::{
    canvas::{Canvas, THUMBNAIL_WIDTH, thumbnail_height},
    controls::Presets,
    tools::{Tool, Tools},
};
use gtk::{glib, prelude::*};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
};

pub struct Sidebar {
    pub widget: gtk::Box,
    list: gtk::ListView,
    selection: gtk::SingleSelection,
    canvas: Rc<RefCell<Option<Canvas>>>,
    /// The pictures of the rows that exist right now, by page.
    rows: Rc<RefCell<HashMap<usize, gtk::Picture>>>,
    /// Set while the selection follows the canvas instead of leading it.
    following: Rc<Cell<bool>>,
    tools: Rc<Tools>,
    presets: [Presets; 2],
    brushes: gtk::Stack,
}

fn show_thumbnail(canvas: &Canvas, page: usize, picture: &gtk::Picture) {
    let size = canvas.pdf().pages()[page].size;
    picture.set_size_request(THUMBNAIL_WIDTH as i32, thumbnail_height(size).round() as i32);
    picture.set_paintable(canvas.thumbnail(page).as_ref());
}

impl Sidebar {
    pub fn new(tools: Rc<Tools>) -> Self {
        let canvas: Rc<RefCell<Option<Canvas>>> = Rc::default();
        let rows: Rc<RefCell<HashMap<usize, gtk::Picture>>> = Rc::default();
        let following = Rc::new(Cell::new(false));

        let factory = gtk::SignalListItemFactory::new();
        factory.connect_setup(|_, item| {
            let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
            let picture = gtk::Picture::builder().halign(gtk::Align::Center).css_classes(["thumbnail"]).build();
            let row = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).build();
            row.append(&picture);
            row.append(&gtk::Label::builder().css_classes(["caption", "numeric"]).build());
            item.set_child(Some(&row));
        });
        let parts = |item: &glib::Object| {
            let item = item.downcast_ref::<gtk::ListItem>()?;
            let picture = item.child()?.first_child()?.downcast::<gtk::Picture>().ok()?;
            Some((item.position() as usize, picture))
        };
        factory.connect_bind(glib::clone!(
            #[strong]
            canvas,
            #[strong]
            rows,
            move |_, item| {
                let (Some((page, picture)), Some(canvas)) = (parts(item), &*canvas.borrow()) else { return };
                if let Some(label) = picture.next_sibling().and_downcast::<gtk::Label>() {
                    label.set_label(&(page + 1).to_string());
                }
                show_thumbnail(canvas, page, &picture);
                rows.borrow_mut().insert(page, picture);
            }
        ));
        factory.connect_unbind(glib::clone!(
            #[strong]
            rows,
            move |_, item| {
                let Some((_, picture)) = parts(item) else { return };
                rows.borrow_mut().retain(|_, p| *p != picture);
            }
        ));

        let selection = gtk::SingleSelection::builder().autoselect(false).can_unselect(true).build();
        selection.connect_selected_notify(glib::clone!(
            #[strong]
            canvas,
            #[strong]
            following,
            move |selection| {
                let page = selection.selected();
                if let Some(canvas) = &*canvas.borrow()
                    && page != gtk::INVALID_LIST_POSITION
                    && !following.get()
                {
                    canvas.go_to(page as usize);
                }
            }
        ));
        let list = gtk::ListView::builder().model(&selection).factory(&factory).css_classes(["thumbnails"]).build();
        let scroller = gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).child(&list).build();

        let presets = [Tool::Pen, Tool::Marker].map(Presets::new);
        let brushes = gtk::Stack::builder().transition_type(gtk::StackTransitionType::Crossfade).build();
        for (presets, (name, title)) in presets.iter().zip([("pen", "Pens"), ("marker", "Markers")]) {
            brushes.add_titled(&presets.widget, Some(name), title);
        }
        let switcher = gtk::StackSwitcher::builder().stack(&brushes).halign(gtk::Align::Center).css_classes(["small"]).build();
        let below = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(8).css_classes(["presets"]).build();
        below.append(&switcher);
        below.append(&brushes);

        let widget = gtk::Box::builder().orientation(gtk::Orientation::Vertical).css_classes(["sidebar-content"]).build();
        widget.append(&scroller);
        widget.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        widget.append(&below);
        Self { widget, list, selection, canvas, rows, following, tools, presets, brushes }
    }

    /// Shows the pages of a document, or the ones that were added to it.
    pub fn set_canvas(&self, canvas: Option<&Canvas>) {
        self.following.set(true);
        if self.canvas.borrow().as_ref() != canvas {
            self.selection.set_model(gtk::gio::ListModel::NONE);
            self.canvas.replace(canvas.cloned());
            self.selection.set_model(Some(&gtk::StringList::new(&[])));
        }
        let count = canvas.map_or(0, |c| c.pdf().pages().len()) as u32;
        if let Some(list) = self.selection.model().and_downcast::<gtk::StringList>() {
            let new: Vec<String> = (list.n_items() + 1..=count).map(|n| n.to_string()).collect();
            if !new.is_empty() {
                list.splice(list.n_items(), 0, &new.iter().map(String::as_str).collect::<Vec<_>>());
            }
        }
        self.following.set(false);
    }

    /// Follows the canvas to the page in view.
    pub fn follow(&self) {
        let Some(page) = self.canvas.borrow().as_ref().map(|c| c.current_page() as u32) else { return };
        if self.selection.selected() != page {
            self.following.set(true);
            self.selection.set_selected(page);
            self.following.set(false);
            self.list.scroll_to(page, gtk::ListScrollFlags::NONE, None);
        }
    }

    pub fn update_thumbnail(&self, canvas: &Canvas, page: usize) {
        if self.canvas.borrow().as_ref() == Some(canvas)
            && let Some(picture) = self.rows.borrow().get(&page)
        {
            show_thumbnail(canvas, page, picture);
        }
    }

    pub fn refresh(&self) {
        for presets in &self.presets {
            presets.refresh(&self.tools);
        }
        match self.tools.active() {
            Tool::Pen => self.brushes.set_visible_child_name("pen"),
            Tool::Marker => self.brushes.set_visible_child_name("marker"),
            _ => {}
        }
    }
}
