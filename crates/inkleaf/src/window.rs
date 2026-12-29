//! The main window: tabs, the floating controls, and the actions behind them.

use crate::{
    canvas::{Canvas, Fit},
    controls::{Controls, icon_button, separator},
    files::Document,
    panel::Panel,
    papers::{self, Purpose, Scope},
    settings::Settings,
    sidebar::Sidebar,
    tools::{
        Choice, ERASERS, FEELS, FILLS, PALETTES, PARTS, PATTERNS, PENS, ROUTES, SHAPES, SYMMETRIES, TEMPLATES, TIPS, TOOLS, Tool, Tools,
        id_of, rgb, value_of,
    },
};
use adw::prelude::*;
use gtk::{gdk, gio, glib};
use inkleaf_core::{Connector, Content, InkStyle, Label, Node, Paper};
use kurbo::Size;
use std::{cell::RefCell, rc::Rc};

pub struct Window {
    pub window: adw::ApplicationWindow,
    pub toasts: adw::ToastOverlay,
    tabs: adw::TabView,
    documents: RefCell<Vec<Rc<Document>>>,
    pub tools: Rc<Tools>,
    page_button: adw::SplitButton,
    /// Files from before, on the start page.
    recent: gtk::ListBox,
    title: adw::WindowTitle,
    /// The start page, or the open documents.
    content: gtk::Stack,
    split: adw::OverlaySplitView,
    sidebar: Sidebar,
    panel_split: adw::OverlaySplitView,
    panel: Panel,
    controls: Controls,
    palette: gtk::Popover,
    palette_controls: Controls,
    /// Where the text of a node or line is typed.
    editor: gtk::Popover,
    editor_text: gtk::TextView,
    page_entry: gtk::Entry,
    page_count: gtk::Label,
    zoom: gtk::MenuButton,
    chrome: Vec<gtk::Widget>,
}

fn menu(sections: &[&[(&str, &str)]]) -> gio::Menu {
    let menu = gio::Menu::new();
    for section in sections {
        let items = gio::Menu::new();
        for (label, action) in *section {
            items.append(Some(label), Some(action));
        }
        menu.append_section(None, &items);
    }
    menu
}

/// A rounded bar that floats over the page.
fn floating(children: &[&gtk::Widget], valign: gtk::Align) -> gtk::Box {
    let bar = gtk::Box::builder().spacing(4).halign(gtk::Align::Center).valign(valign).css_classes(["ink-bar"]).build();
    for child in children {
        bar.append(*child);
    }
    bar
}

impl Window {
    pub fn new(app: &adw::Application) -> Rc<Self> {
        let tools = Rc::new(Tools::default());
        let settings = Settings::read();
        settings.restore(&tools);
        let sidebar = Sidebar::new(tools.clone());
        let panel = Panel::new(tools.clone());
        let controls = Controls::new(tools.clone());
        let palette_controls = Controls::new(tools.clone());

        let title = adw::WindowTitle::new("Inkleaf", "");
        let header = adw::HeaderBar::builder().title_widget(&title).build();
        let sidebar_button = gtk::ToggleButton::builder()
            .icon_name("sidebar-show-symbolic")
            .tooltip_text("Pages and pens (F9)")
            .action_name("win.sidebar")
            .focus_on_click(false)
            .build();
        header.pack_start(&sidebar_button);
        header.pack_start(&icon_button("document-new-symbolic", "New notebook (Ctrl+N)", "win.new-notebook"));
        header.pack_start(&icon_button("document-open-symbolic", "Open (Ctrl+O)", "win.open"));
        header.pack_start(&icon_button("document-save-symbolic", "Save (Ctrl+S)", "win.save"));
        header.pack_start(&icon_button("edit-undo-symbolic", "Undo (Ctrl+Z)", "win.undo"));
        header.pack_start(&icon_button("edit-redo-symbolic", "Redo (Ctrl+Shift+Z)", "win.redo"));
        let main_menu = menu(&[&[("Save as…", "win.save-as"), ("Close document", "win.close-tab")], &[("Full screen", "win.fullscreen")]]);
        main_menu.append_section(None, &menu(&[&[("About Inkleaf", "win.about")]]));
        header.pack_end(
            &gtk::MenuButton::builder()
                .icon_name("open-menu-symbolic")
                .tooltip_text("Main menu")
                .menu_model(&main_menu)
                .primary(true)
                .build(),
        );

        header.pack_end(
            &gtk::ToggleButton::builder()
                .icon_name("inkleaf-adjust-symbolic")
                .tooltip_text("Adjust pens and sketching (F8)")
                .action_name("win.panel")
                .focus_on_click(false)
                .build(),
        );

        let tabs = adw::TabView::new();
        let tab_bar = adw::TabBar::builder().view(&tabs).autohide(true).build();

        // Everything about the ink, right above the page.
        let top = floating(&[controls.widget.upcast_ref()], gtk::Align::Start);
        top.add_css_class("tall");

        // Everything about moving around, right below it.
        let page_entry = gtk::Entry::builder()
            .width_chars(4)
            .max_width_chars(4)
            .xalign(1.0)
            .input_purpose(gtk::InputPurpose::Digits)
            .tooltip_text("Go to a page")
            .css_classes(["numeric"])
            .build();
        let page_count = gtk::Label::builder().css_classes(["numeric", "dim-label"]).build();
        let zoom_menu = menu(&[
            &[("Fit width", "win.fit::width"), ("Fit page", "win.fit::page")],
            &[
                ("50 %", "win.zoom(0.5)"),
                ("75 %", "win.zoom(0.75)"),
                ("100 %", "win.zoom(1.0)"),
                ("150 %", "win.zoom(1.5)"),
                ("200 %", "win.zoom(2.0)"),
                ("400 %", "win.zoom(4.0)"),
            ],
        ]);
        let zoom = gtk::MenuButton::builder()
            .menu_model(&zoom_menu)
            .direction(gtk::ArrowType::Up)
            .always_show_arrow(false)
            .tooltip_text("Zoom")
            .css_classes(["flat", "numeric", "zoom"])
            .build();
        let page_menu = gio::Menu::new();
        let quick = gio::Menu::new();
        for pattern in &PATTERNS {
            quick.append(Some(pattern.label), Some(&format!("win.add-page::{}", pattern.id)));
        }
        page_menu.append_section(None, &menu(&[&[("Set up paper…", "win.page-setup")]]));
        page_menu.append_section(Some("Add a page"), &quick);
        let page_button = adw::SplitButton::builder()
            .icon_name("inkleaf-add-page-symbolic")
            .menu_model(&page_menu)
            .direction(gtk::ArrowType::Up)
            .dropdown_tooltip("Choose the paper")
            .css_classes(["flat"])
            .build();
        page_button.set_action_name(Some("win.another-page"));
        let bottom = floating(
            &[
                icon_button("go-previous-symbolic", "Previous page", "win.previous-page").upcast_ref(),
                page_entry.upcast_ref(),
                page_count.upcast_ref(),
                icon_button("go-next-symbolic", "Next page", "win.next-page").upcast_ref(),
                page_button.upcast_ref(),
                icon_button("inkleaf-paper-symbolic", "Change the paper of this page…", "win.page-paper").upcast_ref(),
                separator().upcast_ref(),
                icon_button("zoom-out-symbolic", "Zoom out (Ctrl+−)", "win.zoom-out").upcast_ref(),
                zoom.upcast_ref(),
                icon_button("zoom-in-symbolic", "Zoom in (Ctrl++)", "win.zoom-in").upcast_ref(),
                icon_button("inkleaf-fit-width-symbolic", "Fit width (Ctrl+6)", "win.fit::width").upcast_ref(),
                icon_button("view-fullscreen-symbolic", "Full screen (F11)", "win.fullscreen").upcast_ref(),
            ],
            gtk::Align::End,
        );

        let desk = gtk::Overlay::builder().child(&tabs).css_classes(["desk"]).build();
        desk.add_overlay(&top);
        desk.add_overlay(&bottom);

        let panel_split = adw::OverlaySplitView::builder()
            .sidebar(&panel.widget)
            .content(&desk)
            .sidebar_position(gtk::PackType::End)
            .show_sidebar(settings.panel())
            .min_sidebar_width(290.0)
            .max_sidebar_width(300.0)
            .build();
        let split = adw::OverlaySplitView::builder()
            .sidebar(&sidebar.widget)
            .content(&panel_split)
            .min_sidebar_width(210.0)
            .max_sidebar_width(230.0)
            .build();

        let choices = gtk::Box::builder().spacing(12).halign(gtk::Align::Center).build();
        choices.append(&gtk::Button::builder().label("Open…").action_name("win.open").css_classes(["pill", "suggested-action"]).build());
        choices.append(&gtk::Button::builder().label("New notebook").action_name("win.new-notebook").css_classes(["pill"]).build());
        let recent = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build();
        let below = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(28).build();
        below.append(&choices);
        below.append(&adw::Clamp::builder().maximum_size(520).child(&recent).build());
        let start = adw::StatusPage::builder()
            .icon_name("inkleaf-pen-symbolic")
            .title("Open a PDF to write on")
            .description("Drop one here, or start a notebook")
            .child(&below)
            .build();
        let content = gtk::Stack::builder().transition_type(gtk::StackTransitionType::Crossfade).build();
        content.add_named(&start, Some("start"));
        content.add_named(&split, Some("documents"));

        let toasts = adw::ToastOverlay::new();
        toasts.set_child(Some(&content));
        let view = adw::ToolbarView::builder().content(&toasts).build();
        view.add_top_bar(&header);
        view.add_top_bar(&tab_bar);

        let window = adw::ApplicationWindow::builder()
            .application(app)
            .title("Inkleaf")
            .default_width(1180)
            .default_height(860)
            .width_request(720)
            .height_request(480)
            .content(&view)
            .build();
        if let Some((width, height, maximized)) = settings.window() {
            window.set_default_size(width, height);
            window.set_maximized(maximized);
        }
        // On narrow windows the page and its controls need all the room. The
        // panels then open over the page. The last one that fits counts.
        let below = |width| {
            let condition = adw::BreakpointCondition::new_length(adw::BreakpointConditionLengthType::MaxWidth, width, adw::LengthUnit::Sp);
            adw::Breakpoint::new(condition)
        };
        let (medium, narrow) = (below(1240.0), below(960.0));
        for (breakpoint, splits) in [(medium, &[&panel_split][..]), (narrow, &[&panel_split, &split])] {
            for split in splits {
                breakpoint.add_setter(*split, "collapsed", Some(&true.to_value()));
                breakpoint.add_setter(*split, "show-sidebar", Some(&false.to_value()));
            }
            window.add_breakpoint(breakpoint);
        }

        let undo = icon_button("edit-undo-symbolic", "Undo", "win.undo");
        let redo = icon_button("edit-redo-symbolic", "Redo", "win.redo");
        let paper = icon_button("inkleaf-paper-symbolic", "Change the paper of this page…", "win.page-paper");
        for widget in [separator().upcast_ref::<gtk::Widget>(), undo.upcast_ref(), redo.upcast_ref(), paper.upcast_ref()] {
            palette_controls.tools_row.append(widget);
        }
        let palette = gtk::Popover::builder().child(&palette_controls.widget).css_classes(["palette"]).build();
        palette.set_parent(&desk);
        let editor_text = gtk::TextView::builder()
            .accepts_tab(false)
            .wrap_mode(gtk::WrapMode::WordChar)
            .width_request(220)
            .height_request(54)
            .top_margin(6)
            .bottom_margin(6)
            .left_margin(8)
            .right_margin(8)
            .build();
        // The pen can go on at once, so this must not catch the next tap.
        let editor = gtk::Popover::builder().child(&editor_text).autohide(false).css_classes(["editor"]).build();
        editor.set_parent(&desk);

        let this = Rc::new(Self {
            window,
            toasts,
            tabs,
            documents: RefCell::default(),
            tools,
            title,
            content,
            split,
            sidebar,
            panel_split,
            panel,
            recent,
            page_button,
            controls,
            palette,
            palette_controls,
            editor,
            editor_text,
            page_entry,
            page_count,
            zoom,
            chrome: vec![header.upcast(), tab_bar.upcast()],
        });
        this.connect();
        this.add_actions();
        this.refresh();
        this
    }

    /// The window's parts hold the window only weakly. This is what keeps it.
    fn connect(self: &Rc<Self>) {
        self.tabs.connect_selected_page_notify(glib::clone!(
            #[weak(rename_to = this)]
            self,
            move |_| this.refresh()
        ));
        self.tabs.connect_close_page(glib::clone!(
            #[weak(rename_to = this)]
            self,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |tabs, page| {
                glib::spawn_future_local(glib::clone!(
                    #[strong]
                    this,
                    #[strong]
                    tabs,
                    #[strong]
                    page,
                    async move {
                        let document = this.document_in(&page);
                        let close = match &document {
                            Some(document) => this.may_close(document).await,
                            None => true,
                        };
                        if let (true, Some(document)) = (close, document) {
                            document.remember();
                            this.documents.borrow_mut().retain(|d| !Rc::ptr_eq(d, &document));
                        }
                        tabs.close_page_finish(&page, close);
                        this.refresh();
                    }
                ));
                glib::Propagation::Stop
            }
        ));
        self.window.connect_close_request(glib::clone!(
            #[strong(rename_to = this)]
            self,
            move |window| {
                if this.documents.borrow().iter().all(|d| !d.canvas.is_dirty()) {
                    this.leave();
                    return glib::Propagation::Proceed;
                }
                glib::spawn_future_local(glib::clone!(
                    #[strong]
                    this,
                    #[strong]
                    window,
                    async move {
                        let documents = this.documents.borrow().clone();
                        for document in documents {
                            if document.canvas.is_dirty() {
                                this.tabs.set_selected_page(&document.tab);
                            }
                            if !this.may_close(&document).await {
                                return;
                            }
                        }
                        this.leave();
                        window.destroy();
                    }
                ));
                glib::Propagation::Stop
            }
        ));
        self.editor_text.buffer().connect_changed(glib::clone!(
            #[weak(rename_to = this)]
            self,
            move |buffer| {
                if let Some(canvas) = this.canvas().filter(|_| this.editor.is_visible()) {
                    canvas.set_label(&buffer.text(&buffer.start_iter(), &buffer.end_iter(), false));
                }
            }
        ));
        let keys = gtk::EventControllerKey::new();
        keys.connect_key_pressed(glib::clone!(
            #[weak(rename_to = this)]
            self,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, key, _, state| {
                let enter = matches!(key, gdk::Key::Return | gdk::Key::KP_Enter) && !state.contains(gdk::ModifierType::SHIFT_MASK);
                if !enter && key != gdk::Key::Escape {
                    return glib::Propagation::Proceed;
                }
                this.type_label(false);
                glib::Propagation::Stop
            }
        ));
        self.editor_text.add_controller(keys);
        self.page_entry.connect_activate(glib::clone!(
            #[weak(rename_to = this)]
            self,
            move |entry| {
                let Some(canvas) = this.canvas() else { return };
                if let Ok(page) = entry.text().trim().parse::<usize>() {
                    canvas.go_to(page.clamp(1, canvas.pdf().pages().len()) - 1);
                }
                canvas.grab_focus();
                this.refresh();
            }
        ));
        self.window.connect_fullscreened_notify(glib::clone!(
            #[weak(rename_to = this)]
            self,
            move |window| {
                let full = window.is_fullscreen();
                for widget in &this.chrome {
                    widget.set_visible(!full);
                }
                this.split.set_show_sidebar(!full && !this.split.is_collapsed());
                if full {
                    this.panel_split.set_show_sidebar(false);
                }
            }
        ));
        let drop = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
        drop.connect_drop(glib::clone!(
            #[weak(rename_to = this)]
            self,
            #[upgrade_or]
            false,
            move |_, files, _, _| {
                let Ok(files) = files.get::<gdk::FileList>() else { return false };
                this.open_files(files.files());
                true
            }
        ));
        self.window.add_controller(drop);

        // Plain letters go on the window, so that text fields get them first.
        let letters = gtk::ShortcutController::new();
        let add = |action: &str, id: &str, keys: &[&str]| {
            for key in keys {
                let (trigger, action) = (gtk::ShortcutTrigger::parse_string(key), gtk::NamedAction::new(action));
                letters.add_shortcut(gtk::Shortcut::with_arguments(trigger, Some(action), &id.to_variant()));
            }
        };
        TOOLS.iter().for_each(|t| add("win.tool", t.id, t.keys));
        PARTS.iter().for_each(|p| add("win.part", p.id, p.keys));
        SHAPES.iter().for_each(|s| add("win.shape", s.id, s.keys));
        for (key, action) in [
            ("Escape", "win.escape"),
            ("Delete", "win.delete"),
            ("BackSpace", "win.delete"),
            ("<Ctrl>c", "win.copy"),
            ("<Ctrl>x", "win.cut"),
            ("<Ctrl>v", "win.paste"),
            ("<Ctrl>d", "win.duplicate"),
            ("<Ctrl>a", "win.select-all"),
            ("Return", "win.edit-label"),
            ("F2", "win.edit-label"),
            ("y", "win.steady"),
        ] {
            letters.add_shortcut(gtk::Shortcut::new(gtk::ShortcutTrigger::parse_string(key), Some(gtk::NamedAction::new(action))));
        }
        self.window.add_controller(letters);
    }

    /// Remembers everything, right before the window goes away.
    fn leave(&self) {
        self.palette.unparent();
        self.editor.unparent();
        self.documents.borrow().iter().for_each(|d| d.remember());
        let settings = Settings::read();
        settings.store(&self.tools);
        let (width, height) = self.window.default_size();
        settings.set_window(width, height, self.window.is_maximized());
        // On a small window the panel is closed because of its size.
        if !self.panel_split.is_collapsed() {
            settings.set_panel(self.panel_split.shows_sidebar());
        }
        settings.write();
    }

    /// The canvas, if something on it is selected and can be changed.
    fn selection(&self) -> Option<Canvas> {
        self.canvas().filter(|c| matches!(self.tools.active(), Tool::Select | Tool::Diagram) && c.has_selection())
    }

    /// Changes what is selected, or else the pen. The diagram tool goes on
    /// with what was picked last.
    fn restyle(&self, change: impl Fn(InkStyle) -> InkStyle) {
        let selection = self.selection();
        if let Some(canvas) = &selection {
            canvas.restyle_selected(&change);
        }
        if selection.is_none() || self.tools.active() == Tool::Diagram {
            self.tools.restyle(change);
        }
    }

    /// Changes the parts of a diagram that are selected.
    fn change_parts(&self, node: impl Fn(Node) -> Node, line: impl Fn(Connector) -> Connector) {
        if let Some(canvas) = self.selection().filter(|c| c.has_parts()) {
            canvas.change_parts(|c| match c {
                Content::Node(n) => Content::Node(node(n)),
                Content::Connector(l) => Content::Connector(line(l)),
                other => other,
            });
        }
    }

    /// Opens or closes the place to type the text of what is selected.
    fn type_label(&self, open: bool) {
        let Some(canvas) = self.canvas() else { return };
        if self.editor.is_visible() {
            self.editor.popdown();
            canvas.finish_label();
            canvas.grab_focus();
        }
        let Some((text, area)) = canvas.label_text().filter(|_| open) else { return self.refresh() };
        let at = gtk::graphene::Point::new(area.x0 as f32, area.y0 as f32);
        let Some(at) = self.editor.parent().and_then(|desk| canvas.compute_point(&desk, &at)) else { return };
        self.editor.set_pointing_to(Some(&gdk::Rectangle::new(at.x() as i32, at.y() as i32, area.width() as i32, area.height() as i32)));
        let buffer = self.editor_text.buffer();
        buffer.set_text(&text);
        buffer.select_range(&buffer.start_iter(), &buffer.end_iter());
        canvas.start_label();
        self.editor.popup();
        self.editor_text.grab_focus();
    }

    /// The paper for one more page: like the one in view.
    fn next_paper(&self) -> Paper {
        let canvas = self.canvas();
        canvas.and_then(|c| c.paper_of(c.current_page()).or(c.notebook())).unwrap_or(self.tools.paper.get())
    }

    fn add_actions(self: &Rc<Self>) {
        let simple = |name: &str, run: fn(&Rc<Window>)| {
            let action = gio::SimpleAction::new(name, None);
            action.connect_activate(glib::clone!(
                #[weak(rename_to = this)]
                self,
                move |_, _| {
                    run(&this);
                    this.refresh();
                }
            ));
            self.window.add_action(&action);
        };
        fn on_canvas(this: &Rc<Window>, run: impl FnOnce(&Canvas)) {
            if let Some(canvas) = this.canvas() {
                run(&canvas);
            }
        }
        simple("refresh", |_| {});
        simple("new-notebook", |w| {
            let this = Rc::downgrade(w);
            papers::show(&w.window, &w.tools, Purpose::Notebook, Size::ZERO, move |answer| {
                if let Some(w) = this.upgrade() {
                    w.new_notebook(answer.pages);
                }
            });
        });
        simple("page-setup", |w| {
            let this = Rc::downgrade(w);
            let Some(size) = w.canvas().and_then(|c| Some(c.pdf().pages().last()?.size)) else { return };
            papers::show(&w.window, &w.tools, Purpose::Page, size, move |_| {
                if let Some(w) = this.upgrade() {
                    w.add_page_like(w.tools.paper.get());
                }
            });
        });
        simple("page-paper", |w| {
            let Some(canvas) = w.canvas() else { return };
            let page = canvas.current_page();
            if let Some(paper) = canvas.paper_of(page) {
                w.tools.paper.set(paper);
            }
            let (tools, size) = (w.tools.clone(), canvas.pdf().pages()[page].size);
            papers::show(&w.window, &w.tools, Purpose::Change, size, move |answer| {
                let count = canvas.pdf().pages().len();
                let pages = match answer.scope {
                    Scope::This => page..page + 1,
                    Scope::FromHere => page..count,
                    Scope::All => 0..count,
                };
                canvas.set_paper(pages, (!answer.original).then(|| tools.paper.get()));
            });
        });
        simple("another-page", |w| w.add_page_like(w.next_paper()));
        simple("edit-label", |w| w.type_label(true));
        simple("copy", |w| on_canvas(w, Canvas::copy_selected));
        simple("cut", |w| {
            on_canvas(w, |c| {
                c.copy_selected();
                c.delete_selected();
            });
        });
        simple("delete", |w| on_canvas(w, Canvas::delete_selected));
        simple("duplicate", |w| on_canvas(w, Canvas::duplicate_selected));
        simple("paste", |w| {
            w.tools.select(Tool::Select);
            on_canvas(w, Canvas::paste);
        });
        simple("select-all", |w| {
            w.tools.select(Tool::Select);
            on_canvas(w, Canvas::select_all);
        });
        simple("escape", |w| match w.canvas().filter(|c| c.has_selection()) {
            Some(canvas) => canvas.clear_selection(),
            None => w.window.unfullscreen(),
        });
        simple("save-pen", |w| {
            let style = w.tools.style();
            let mut saved = w.tools.favourites.borrow_mut();
            if !saved.contains(&style) {
                saved.push(style);
            }
        });
        simple("open", |w| {
            glib::spawn_future_local(w.clone().open_dialog());
        });
        simple("save", |w| w.start_save(false));
        simple("save-as", |w| w.start_save(true));
        simple("close-tab", |w| {
            if let Some(page) = w.tabs.selected_page() {
                w.tabs.close_page(&page);
            }
        });
        simple("undo", |w| on_canvas(w, Canvas::undo));
        simple("redo", |w| on_canvas(w, Canvas::redo));
        simple("zoom-in", |w| on_canvas(w, |c| c.zoom_by(1.2)));
        simple("zoom-out", |w| on_canvas(w, |c| c.zoom_by(1.0 / 1.2)));
        simple("next-page", |w| on_canvas(w, |c| c.go_to(c.current_page() + 1)));
        simple("previous-page", |w| on_canvas(w, |c| c.go_to(c.current_page().saturating_sub(1))));
        simple("fullscreen", |w| w.window.set_fullscreened(!w.window.is_fullscreen()));
        simple("about", |w| {
            let about = adw::AboutDialog::builder()
                .application_name("Inkleaf")
                .version(env!("CARGO_PKG_VERSION"))
                .comments("Write, sketch and make diagrams on PDFs")
                .application_icon("io.github.shuvam_banerji_seal.Inkleaf")
                .developer_name("Shuvam Banerji Seal")
                .website("https://github.com/Shuvam-Banerji-Seal/inkleaf")
                .issue_url("https://github.com/Shuvam-Banerji-Seal/inkleaf/issues")
                .license_type(gtk::License::MitX11)
                .build();
            about.present(Some(&w.window));
        });

        // Actions that pick one of several things by name.
        let pick = |name: &str, run: fn(&Rc<Window>, &str)| {
            let action = gio::SimpleAction::new_stateful(name, Some(glib::VariantTy::STRING), &"".to_variant());
            action.connect_activate(glib::clone!(
                #[weak(rename_to = this)]
                self,
                move |_, id| {
                    if let Some(id) = id.and_then(|v| v.str()) {
                        run(&this, id);
                        this.refresh();
                    }
                }
            ));
            self.window.add_action(&action);
        };
        fn with<T: Copy>(choices: &[Choice<T>], id: &str, set: impl FnOnce(T)) {
            if let Some(value) = value_of(choices, id) {
                set(value);
            }
        }
        pick("tool", |w, id| with(&TOOLS, id, |t| w.tools.select(t)));
        pick("pen", |w, id| with(&PENS, id, |p| w.tools.set_pen(p)));
        pick("shape", |w, id| with(&SHAPES, id, |s| w.tools.set_shape(s)));
        pick("part", |w, id| with(&PARTS, id, |p| w.tools.set_part(p)));
        pick("fill", |w, id| {
            with(&FILLS, id, |fill| {
                w.tools.fill.set(fill);
                w.change_parts(|n| Node { fill, ..n }, |l| l);
            });
        });
        pick("route", |w, id| {
            with(&ROUTES, id, |route| {
                w.tools.route.set(route);
                w.change_parts(|n| n, |l| Connector { route, ..l });
            });
        });
        pick("tips", |w, id| {
            with(&TIPS, id, |tips| {
                w.tools.tips.set(tips);
                w.change_parts(|n| n, |l| Connector { tips, ..l });
            });
        });
        pick("template", |w, id| {
            with(&TEMPLATES, id, |t| {
                w.tools.select(Tool::Diagram);
                on_canvas(w, |c| c.insert_template(t));
            });
        });
        pick("palette", |w, id| with(&PALETTES, id, |p| w.tools.use_palette(p)));
        // Actions that turn something on and off.
        let flip = |name: &str, on: bool, run: fn(&Rc<Window>) -> bool| {
            let action = gio::SimpleAction::new_stateful(name, None, &on.to_variant());
            action.connect_activate(glib::clone!(
                #[weak(rename_to = this)]
                self,
                move |action, _| {
                    action.set_state(&run(&this).to_variant());
                    this.refresh();
                }
            ));
            self.window.add_action(&action);
        };
        flip("dashed", self.tools.dashed.get(), |w| {
            let dashed = !w.tools.dashed.get();
            w.tools.dashed.set(dashed);
            w.change_parts(|n| n, |l| Connector { dashed, ..l });
            dashed
        });
        flip("steady", self.tools.steady_on.get(), |w| {
            let steady = !w.tools.steady_on.get();
            w.tools.steady_on.set(steady);
            // Turning it on has to do something.
            if steady && w.tools.steady.get() < 0.05 {
                w.tools.steady.set(0.4);
            }
            steady
        });
        pick("eraser", |w, id| with(&ERASERS, id, |e| w.tools.set_eraser(e)));
        pick("pressure", |w, id| with(&FEELS, id, |f| w.tools.feel.set(f)));
        pick("symmetry", |w, id| with(&SYMMETRIES, id, |s| w.tools.symmetry.set(s)));
        pick("add-page", |w, id| {
            with(&PATTERNS, id, |p| {
                // The one that was set up, if it is of this kind.
                let set_up = w.tools.paper.get();
                w.add_page_like(if set_up.pattern == p { set_up } else { Paper::new(p) });
            });
        });
        pick("fit", |w, id| on_canvas(w, |c| c.set_fit(if id == "page" { Fit::Page } else { Fit::Width })));

        self.with_value("zoom", |w, zoom: f64| on_canvas(w, |c| c.set_zoom(zoom)));
        self.with_value("color", |w, hex: u32| w.restyle(|s| InkStyle { color: rgb(hex), ..s }));
        self.with_value("width", |w, width: f64| w.restyle(|s| InkStyle { width, ..s }));
        self.with_value("opacity", |w, opacity: f64| w.restyle(|s| InkStyle { opacity, ..s }));
        self.with_value("preset", |w, (marker, hex, width): (bool, u32, f64)| {
            w.tools.select(if marker { Tool::Marker } else { Tool::Pen });
            w.tools.restyle(|s| InkStyle { color: rgb(hex), width, ..s });
        });
        self.with_value("use-pen", |w, index: u32| {
            let pen = w.tools.favourites.borrow().get(index as usize).copied();
            if let Some(pen) = pen {
                w.tools.use_style(pen);
            }
        });
        self.with_value("remove-pen", |w, index: u32| {
            let mut saved = w.tools.favourites.borrow_mut();
            if (index as usize) < saved.len() {
                saved.remove(index as usize);
            }
        });
        self.with_value("text-size", |w, size: f64| {
            w.tools.text_size.set(size);
            let label = |l: Option<Label>| l.map(|l| Label { size, ..l });
            w.change_parts(|n| Node { label: label(n.label.clone()), ..n }, |l| Connector { label: label(l.label.clone()), ..l });
        });
        self.with_value("palette-set", |w, (index, hex): (u32, u32)| {
            w.tools.set_palette_color(index as usize, rgb(hex));
            w.restyle(|s| InkStyle { color: rgb(hex), ..s });
        });
        self.with_value("palette-remove", |w, index: u32| w.tools.remove_palette_color(index as usize));
        self.with_value("open-recent", |w, uri: String| w.open_files(vec![gio::File::for_uri(&uri)]));
        self.window.add_action(&gio::PropertyAction::new("panel", &self.panel_split, "show-sidebar"));
        self.window.add_action(&gio::PropertyAction::new("sidebar", &self.split, "show-sidebar"));
    }

    /// An action that comes with a value of this type.
    fn with_value<T: glib::variant::FromVariant + 'static>(self: &Rc<Self>, name: &str, run: fn(&Rc<Window>, T)) {
        let action = gio::SimpleAction::new(name, Some(&T::static_variant_type()));
        action.connect_activate(glib::clone!(
            #[weak(rename_to = this)]
            self,
            move |_, value| {
                if let Some(value) = value.and_then(|v| v.get::<T>()) {
                    run(&this, value);
                    this.refresh();
                }
            }
        ));
        self.window.add_action(&action);
    }

    fn add_page_like(self: &Rc<Self>, paper: Paper) {
        if let Some(document) = self.document() {
            self.add_page(document, paper, true);
        }
    }

    /// Keeps an empty page at the end of a notebook.
    fn grow(self: &Rc<Self>, canvas: &Canvas, page: usize) {
        let last = page + 1 == canvas.pdf().pages().len();
        let paper = canvas.paper_of(page).or(canvas.notebook());
        if let Some(paper) = paper.filter(|_| canvas.notebook().is_some() && self.tools.grow.get() && last && canvas.has_ink(page)) {
            let document = self.documents.borrow().iter().find(|d| d.canvas == *canvas).cloned();
            if let Some(document) = document {
                self.add_page(document, paper, false);
            }
        }
    }

    pub fn add_document(self: &Rc<Self>, file: Option<gio::File>, ours: bool, canvas: Canvas) {
        let tab = self.tabs.append(&canvas.scroller());
        let document = Rc::new(Document::new(file, ours, canvas.clone(), tab.clone()));
        self.documents.borrow_mut().push(document);

        for (signal, run) in [("view-changed", Window::refresh_view as fn(&Window)), ("selection-changed", Window::refresh)] {
            canvas.connect_local(
                signal,
                false,
                glib::clone!(
                    #[weak(rename_to = this)]
                    self,
                    #[upgrade_or]
                    None,
                    move |_| {
                        run(&this);
                        None
                    }
                ),
            );
        }
        for (signal, whole) in [("edited", true), ("thumbnail-changed", false)] {
            canvas.connect_local(
                signal,
                false,
                glib::clone!(
                    #[weak(rename_to = this)]
                    self,
                    #[upgrade_or]
                    None,
                    move |values| {
                        if let (Ok(canvas), Ok(page)) = (values[0].get::<Canvas>(), values[1].get::<u32>()) {
                            this.sidebar.update_thumbnail(&canvas, page as usize);
                            if whole {
                                this.grow(&canvas, page as usize);
                            }
                        }
                        if whole {
                            this.refresh();
                        }
                        None
                    }
                ),
            );
        }
        canvas.connect_local(
            "label",
            false,
            glib::clone!(
                #[weak(rename_to = this)]
                self,
                #[upgrade_or]
                None,
                move |values| {
                    this.type_label(values[1].get().unwrap_or(false));
                    None
                }
            ),
        );
        let right_click = gtk::GestureClick::builder().button(gdk::BUTTON_SECONDARY).build();
        right_click.connect_pressed(glib::clone!(
            #[weak(rename_to = this)]
            self,
            #[weak]
            canvas,
            move |_, _, x, y| {
                let at = gtk::graphene::Point::new(x as f32, y as f32);
                if let Some(at) = this.palette.parent().and_then(|desk| canvas.compute_point(&desk, &at)) {
                    this.palette.set_pointing_to(Some(&gdk::Rectangle::new(at.x() as i32, at.y() as i32, 1, 1)));
                    this.palette.popup();
                }
            }
        ));
        canvas.add_controller(right_click);

        self.tabs.set_selected_page(&tab);
        self.refresh();
        canvas.grab_focus();
    }

    fn document_in(&self, tab: &adw::TabPage) -> Option<Rc<Document>> {
        self.documents.borrow().iter().find(|d| d.tab == *tab).cloned()
    }

    pub fn document(&self) -> Option<Rc<Document>> {
        self.document_in(&self.tabs.selected_page()?)
    }

    /// The tab with this file, if it is open already.
    pub fn document_of(&self, file: &gio::File) -> Option<Rc<Document>> {
        self.documents.borrow().iter().find(|d| d.is(file)).cloned()
    }

    pub fn show(&self, document: &Document) {
        self.tabs.set_selected_page(&document.tab);
    }

    fn canvas(&self) -> Option<Canvas> {
        Some(self.document()?.canvas.clone())
    }

    /// Makes everything around the page match the state. Cheap enough to run
    /// after any change, so nothing has to keep track of what changed.
    pub fn refresh(&self) {
        let document = self.document();
        let canvas = document.as_ref().map(|d| &d.canvas);
        let enable = |name: &str, on: bool| {
            if let Some(action) = self.window.lookup_action(name).and_downcast::<gio::SimpleAction>() {
                action.set_enabled(on);
            }
        };
        for name in [
            "save",
            "save-as",
            "close-tab",
            "zoom-in",
            "zoom-out",
            "fit",
            "zoom",
            "next-page",
            "previous-page",
            "add-page",
            "another-page",
            "page-setup",
            "page-paper",
            "template",
            "select-all",
        ] {
            enable(name, canvas.is_some());
        }
        enable("undo", canvas.is_some_and(Canvas::can_undo));
        enable("redo", canvas.is_some_and(Canvas::can_redo));
        let selected = canvas.is_some_and(Canvas::has_selection);
        for name in ["copy", "cut", "delete", "duplicate"] {
            enable(name, selected);
        }
        enable("paste", canvas.is_some() && !self.tools.clipboard.borrow().is_empty());
        self.set_state("pressure", id_of(&FEELS, self.tools.feel.get()));
        if let Some(steady) = self.window.lookup_action("steady").and_downcast::<gio::SimpleAction>() {
            steady.set_state(&self.tools.steady_on.get().to_variant());
        }
        self.set_state("symmetry", id_of(&SYMMETRIES, self.tools.symmetry.get()));
        let paper = self.next_paper();
        if let Some(pattern) = PATTERNS.iter().find(|p| p.value == paper.pattern) {
            self.page_button.set_tooltip_text(Some(&format!("Add a page: {} (Ctrl+Shift+N)", pattern.label.to_lowercase())));
        }
        self.set_state("tool", id_of(&TOOLS, self.tools.active()));
        self.set_state("pen", if self.tools.active() == Tool::Pen { self.tools.pen().id() } else { "" });
        self.set_state("shape", id_of(&SHAPES, self.tools.shape()));
        self.set_state("part", if self.tools.active() == Tool::Diagram { id_of(&PARTS, self.tools.part.get()) } else { "" });
        self.set_state("fill", id_of(&FILLS, self.tools.fill.get()));
        self.set_state("route", id_of(&ROUTES, self.tools.route.get()));
        self.set_state("tips", id_of(&TIPS, self.tools.tips.get()));
        self.set_state("eraser", id_of(&ERASERS, self.tools.eraser()));

        for document in self.documents.borrow().iter() {
            document.tab.set_title(&document.title());
            document.canvas.update_cursor();
            if !matches!(self.tools.active(), Tool::Select | Tool::Diagram) {
                document.canvas.clear_selection();
            }
        }
        self.title.set_title(&document.as_ref().map_or("Inkleaf".into(), |d| d.title()));
        self.title.set_subtitle(if canvas.is_some_and(Canvas::is_dirty) { "Not saved yet" } else { "" });
        self.window.set_title(Some(&document.as_ref().map_or("Inkleaf".into(), |d| format!("{} – Inkleaf", d.title()))));

        if canvas.is_none() {
            self.show_recent();
        }
        self.content.set_visible_child_name(if canvas.is_some() { "documents" } else { "start" });
        self.controls.refresh();
        self.palette_controls.refresh();
        self.panel.refresh(self.selection().is_some_and(|c| c.has_parts()));
        if canvas.is_none() {
            self.sidebar.set_canvas(None);
        }
        self.sidebar.refresh();
        self.refresh_view();
    }

    fn show_recent(&self) {
        self.recent.remove_all();
        let files = Settings::read().recent().into_iter().map(|r| gio::File::for_uri(&r.uri));
        // Only looks for files on this computer, which is quick.
        for file in files.filter(|f| f.path().is_some_and(|p| p.exists())).take(5) {
            let part = |f: Option<gio::File>| f.and_then(|f| f.path()).map_or_else(String::new, |p| p.display().to_string());
            let name = file.basename().map_or_else(String::new, |n| n.display().to_string());
            let row = adw::ActionRow::builder().title(name).subtitle(part(file.parent())).use_markup(false).activatable(true).build();
            row.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
            row.set_action_target_value(Some(&file.uri().as_str().to_variant()));
            row.set_action_name(Some("win.open-recent"));
            self.recent.append(&row);
        }
        self.recent.set_visible(self.recent.first_child().is_some());
    }

    fn set_state(&self, action: &str, id: &str) {
        if let Some(action) = self.window.lookup_action(action).and_downcast::<gio::SimpleAction>() {
            action.set_state(&id.to_variant());
        }
    }

    /// The part that changes while scrolling.
    fn refresh_view(&self) {
        let Some(canvas) = self.canvas() else { return };
        if !self.page_entry.has_focus() && !self.page_entry.delegate().is_some_and(|d| d.has_focus()) {
            self.page_entry.set_text(&(canvas.current_page() + 1).to_string());
        }
        self.page_count.set_label(&format!("of {}", canvas.pdf().pages().len()));
        self.zoom.set_label(&format!("{:.0} %", canvas.zoom() * 100.0));
        self.set_state(
            "fit",
            match canvas.fit() {
                Fit::Width => "width",
                Fit::Page => "page",
                Fit::Off => "",
            },
        );
        self.sidebar.set_canvas(Some(&canvas));
        self.sidebar.follow();
    }
}
