//! Write and draw on PDFs with a pen.

mod canvas;
mod controls;
mod files;
mod layout;
mod panel;
mod papers;
mod settings;
mod sidebar;
mod text;
mod tools;
mod window;
mod worker;

use adw::prelude::*;
use gtk::{gdk, gio, glib};
use std::{cell::RefCell, rc::Rc};
use window::Window;

/// Also the window class, which tablet drivers go by. Don't change it.
const APP_ID: &str = "io.github.shuvam_banerji_seal.Inkleaf";

/// Letters for the tools are in `tools.rs`.
const KEYS: &[(&str, &[&str])] = &[
    ("win.new-notebook", &["<Ctrl>n"]),
    ("win.another-page", &["<Ctrl><Shift>n"]),
    ("win.open", &["<Ctrl>o"]),
    ("win.save", &["<Ctrl>s"]),
    ("win.save-as", &["<Ctrl><Shift>s"]),
    ("win.close-tab", &["<Ctrl>w"]),
    ("win.undo", &["<Ctrl>z"]),
    ("win.redo", &["<Ctrl><Shift>z", "<Ctrl>y"]),
    ("win.zoom-in", &["<Ctrl>equal", "<Ctrl>plus", "<Ctrl>KP_Add"]),
    ("win.zoom-out", &["<Ctrl>minus", "<Ctrl>KP_Subtract"]),
    ("win.zoom(1.0)", &["<Ctrl>0"]),
    ("win.fit::page", &["<Ctrl>5"]),
    ("win.fit::width", &["<Ctrl>6"]),
    ("win.fullscreen", &["F11", "<Ctrl>l"]),
    ("win.sidebar", &["F9"]),
    ("win.panel", &["F8"]),
];

fn main() -> glib::ExitCode {
    if std::env::args().nth(1).is_some_and(|a| a == "--version") {
        println!("inkleaf {}", env!("CARGO_PKG_VERSION"));
        return glib::ExitCode::SUCCESS;
    }
    gio::resources_register_include!("inkleaf.gresource").expect("the resources are part of the program");
    let app = adw::Application::builder().application_id(APP_ID).flags(gio::ApplicationFlags::HANDLES_OPEN).build();
    app.connect_startup(|app| {
        let css = gtk::CssProvider::new();
        css.load_from_string(include_str!("../resources/style.css"));
        if let Some(display) = gdk::Display::default() {
            gtk::style_context_add_provider_for_display(&display, &css, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
        }
        for (action, keys) in KEYS {
            app.set_accels_for_action(action, keys);
        }
    });

    let window: Rc<RefCell<Option<Rc<Window>>>> = Rc::default();
    app.connect_activate(glib::clone!(
        #[strong]
        window,
        move |app| {
            present(app, &window);
        }
    ));
    app.connect_open(move |app, files, _| present(app, &window).open_files(files.to_vec()));
    app.run()
}

/// Shows the window, or a new one if it was closed.
fn present(app: &adw::Application, window: &RefCell<Option<Rc<Window>>>) -> Rc<Window> {
    let open = window.borrow().clone().filter(|w| app.windows().contains(w.window.upcast_ref()));
    let current = open.unwrap_or_else(|| Window::new(app));
    window.replace(Some(current.clone()));
    current.window.present();
    current
}
