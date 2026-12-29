//! What is remembered between runs, in `~/.config/inkleaf/settings.ini`.

use crate::tools::{
    FEELS, FILLS, MOST_COLORS, ROUTES, SIZES, SYMMETRIES, TIPS, Tools, color_from_text, hex, id_of, style_from_text, style_to_text,
    value_of,
};
use gtk::glib;
use inkleaf_core::{Brush, Paper, Pattern};
use std::path::PathBuf;

const GROUP: &str = "Inkleaf";
const RECENT: usize = 40;

pub struct Settings(glib::KeyFile);

/// A file that was open before, and the page it was left at.
#[derive(Clone, Debug, PartialEq)]
pub struct Recent {
    pub uri: String,
    pub page: usize,
}

fn path() -> PathBuf {
    glib::user_config_dir().join("inkleaf").join("settings.ini")
}

impl Settings {
    /// Always from the disk, since another window may have changed it.
    pub fn read() -> Self {
        let file = glib::KeyFile::new();
        // There is none on the first run.
        let _ = file.load_from_file(path(), glib::KeyFileFlags::KEEP_COMMENTS);
        Self(file)
    }

    pub fn write(&self) {
        let path = path();
        let folder = path.parent().map_or(Ok(()), std::fs::create_dir_all);
        if let Err(e) = folder.map_err(|e| e.to_string()).and_then(|()| self.0.save_to_file(&path).map_err(|e| e.to_string())) {
            eprintln!("The settings could not be saved: {e}");
        }
    }

    fn text(&self, key: &str) -> Option<String> {
        self.0.string(GROUP, key).ok().map(Into::into)
    }

    fn list(&self, key: &str) -> Vec<String> {
        self.0.string_list(GROUP, key).map(|l| l.iter().map(|s| s.to_string()).collect()).unwrap_or_default()
    }

    /// The bindings can read lists but not write them. Items end with a
    /// semicolon, so those within them need a backslash.
    fn set_list(&self, key: &str, items: impl IntoIterator<Item = String>) {
        let items = items.into_iter().map(|i| i.replace('\\', "\\\\").replace(';', "\\;") + ";");
        self.0.set_value(GROUP, key, &items.collect::<String>());
    }

    pub fn restore(&self, tools: &Tools) {
        let flag = |key: &str| self.0.boolean(GROUP, key).ok();
        let number = |key: &str, low: f64, high: f64| self.0.double(GROUP, key).ok().filter(|n| n.is_finite()).map(|n| n.clamp(low, high));
        let styles: Vec<_> = self.list("pens").iter().filter_map(|s| style_from_text(s)).collect();
        tools.restore_styles(&styles, self.text("pen").and_then(|p| Brush::from_id(&p)));
        if self.0.has_key(GROUP, "favourites").unwrap_or(false) {
            tools.favourites.replace(self.list("favourites").iter().filter_map(|s| style_from_text(s)).collect());
        }
        if let Some(feel) = self.text("pressure").and_then(|id| value_of(&FEELS, &id)) {
            tools.feel.set(feel);
        }
        if let Some(symmetry) = self.text("symmetry").and_then(|id| value_of(&SYMMETRIES, &id)) {
            tools.symmetry.set(symmetry);
        }
        for (key, cell) in [
            ("tidy", &tools.tidy),
            ("snap", &tools.snap),
            ("grow", &tools.grow),
            ("landscape", &tools.landscape),
            ("dashed", &tools.dashed),
            ("steady", &tools.steady_on),
        ] {
            cell.set(flag(key).unwrap_or(cell.get()));
        }
        if let Some(fill) = self.text("fill").and_then(|id| value_of(&FILLS, &id)) {
            tools.fill.set(fill);
        }
        if let Some(route) = self.text("route").and_then(|id| value_of(&ROUTES, &id)) {
            tools.route.set(route);
        }
        if let Some(tips) = self.text("tips").and_then(|id| value_of(&TIPS, &id)) {
            tools.tips.set(tips);
        }
        for (key, colors) in [("colors", &tools.pen_colors), ("marker-colors", &tools.marker_colors)] {
            let saved: Vec<_> = self.list(key).iter().filter_map(|c| color_from_text(c)).take(MOST_COLORS).collect();
            if !saved.is_empty() {
                colors.replace(saved);
            }
        }
        tools.text_size.set(number("text-size", 5.0, 72.0).unwrap_or(tools.text_size.get()));
        tools.steady.set(number("steadiness", 0.0, 1.0).unwrap_or(tools.steady.get()));
        tools.eraser_radius.set(number("eraser", 2.0, 60.0).unwrap_or(tools.eraser_radius.get()));
        if let Some(size) = self.text("page-size").and_then(|id| SIZES.iter().find(|s| s.id == id)) {
            tools.size.set(size.id);
        }
        if let Some(paper) = self.text("paper").and_then(|t| paper_from_text(&t)) {
            tools.paper.set(paper);
        }
    }

    pub fn store(&self, tools: &Tools) {
        self.set_list("pens", tools.all_styles().into_iter().map(style_to_text));
        self.set_list("favourites", tools.favourites.borrow().iter().copied().map(style_to_text));
        for (key, text) in [
            ("pen", tools.pen().id()),
            ("pressure", id_of(&FEELS, tools.feel.get())),
            ("symmetry", id_of(&SYMMETRIES, tools.symmetry.get())),
            ("page-size", tools.size.get()),
            ("fill", id_of(&FILLS, tools.fill.get())),
            ("route", id_of(&ROUTES, tools.route.get())),
            ("tips", id_of(&TIPS, tools.tips.get())),
            ("paper", &paper_to_text(tools.paper.get())),
        ] {
            self.0.set_string(GROUP, key, text);
        }
        for (key, cell) in [
            ("tidy", &tools.tidy),
            ("snap", &tools.snap),
            ("grow", &tools.grow),
            ("landscape", &tools.landscape),
            ("dashed", &tools.dashed),
            ("steady", &tools.steady_on),
        ] {
            self.0.set_boolean(GROUP, key, cell.get());
        }
        for (key, colors) in [("colors", &tools.pen_colors), ("marker-colors", &tools.marker_colors)] {
            self.set_list(key, colors.borrow().iter().map(|c| format!("#{:06x}", hex(*c))));
        }
        self.0.set_double(GROUP, "text-size", tools.text_size.get());
        self.0.set_double(GROUP, "steadiness", tools.steady.get());
        self.0.set_double(GROUP, "eraser", tools.eraser_radius.get());
    }

    /// Width, height, and whether the window filled the screen.
    pub fn window(&self) -> Option<(i32, i32, bool)> {
        let size = |key| self.0.integer(GROUP, key).ok().filter(|n| (200..20_000).contains(n));
        Some((size("width")?, size("height")?, self.0.boolean(GROUP, "maximized").unwrap_or(false)))
    }

    pub fn set_window(&self, width: i32, height: i32, maximized: bool) {
        self.0.set_integer(GROUP, "width", width);
        self.0.set_integer(GROUP, "height", height);
        self.0.set_boolean(GROUP, "maximized", maximized);
    }

    pub fn panel(&self) -> bool {
        self.0.boolean(GROUP, "panel").unwrap_or(false)
    }

    pub fn set_panel(&self, shown: bool) {
        self.0.set_boolean(GROUP, "panel", shown);
    }

    /// The newest first.
    pub fn recent(&self) -> Vec<Recent> {
        let read = |line: &String| {
            let (page, uri) = line.split_once(' ')?;
            Some(Recent { uri: uri.into(), page: page.parse().ok()? })
        };
        self.list("recent").iter().filter_map(read).collect()
    }

    pub fn remember(&self, file: Recent) {
        let mut all = self.recent();
        all.retain(|r| r.uri != file.uri);
        all.insert(0, file);
        all.truncate(RECENT);
        self.set_list("recent", all.iter().map(|r| format!("{} {}", r.page, r.uri)));
    }
}

fn paper_to_text(p: Paper) -> String {
    format!("{} {} {} #{:06x} #{:06x}", p.pattern.id(), p.spacing, p.margin, hex(p.lines), hex(p.sheet))
}

fn paper_from_text(text: &str) -> Option<Paper> {
    let parts: Vec<&str> = text.split(' ').collect();
    let [pattern, spacing, margin, lines, sheet] = parts[..] else { return None };
    Some(Paper {
        pattern: Pattern::from_id(pattern)?,
        spacing: spacing.parse().ok().filter(|s: &f64| s.is_finite())?,
        margin: margin.parse().ok()?,
        lines: color_from_text(lines)?,
        sheet: color_from_text(sheet)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::rgb;

    #[test]
    fn everything_comes_back() {
        let settings = Settings(glib::KeyFile::new());
        let before = Tools::default();
        before.set_pen(Brush::Watercolour);
        before.restyle(|s| inkleaf_core::InkStyle { color: rgb(0x123456), ..s });
        before.favourites.borrow_mut().truncate(2);
        before.steady.set(0.7);
        before.tidy.set(false);
        before.size.set("a5");
        before.fill.set(inkleaf_core::Fill::Solid);
        before.set_palette_color(0, rgb(0x00ff00));
        before.remove_palette_color(7);
        before.paper.set(Paper { spacing: 6.5, margin: true, sheet: rgb(0xfaf3e0), ..Paper::new(Pattern::Dotted) });
        settings.store(&before);
        let after = Tools::default();
        settings.restore(&after);
        assert_eq!(after.style(), before.style());
        assert_eq!(*after.favourites.borrow(), *before.favourites.borrow());
        assert_eq!((after.steady.get(), after.tidy.get(), after.size.get(), after.paper.get()), (0.7, false, "a5", before.paper.get()));
        assert_eq!((after.fill.get(), &*after.pen_colors.borrow()), (before.fill.get(), &*before.pen_colors.borrow()));
        before.favourites.borrow_mut().clear();
        settings.store(&before);
        settings.restore(&after);
        assert!(after.favourites.borrow().is_empty(), "removing all of them is remembered too");
    }

    #[test]
    fn an_empty_file_changes_nothing() {
        let (tools, fresh) = (Tools::default(), Tools::default());
        let settings = Settings(glib::KeyFile::new());
        settings.restore(&tools);
        assert_eq!(tools.style(), fresh.style());
        assert_eq!(tools.favourites.borrow().len(), fresh.favourites.borrow().len());
        assert!(settings.window().is_none() && settings.recent().is_empty());
    }

    #[test]
    fn recent_files_move_up_and_do_not_repeat() {
        let settings = Settings(glib::KeyFile::new());
        for (uri, page) in [("file:///a%20b.pdf", 1), ("file:///c.pdf", 2), ("file:///a%20b.pdf", 7)] {
            settings.remember(Recent { uri: uri.into(), page });
        }
        let recent = settings.recent();
        assert_eq!(recent.len(), 2);
        assert_eq!(recent[0], Recent { uri: "file:///a%20b.pdf".into(), page: 7 });
        settings.remember(Recent { uri: "file:///odd;name\\x.pdf".into(), page: 3 });
        assert_eq!(settings.recent()[0].uri, "file:///odd;name\\x.pdf");
        assert_eq!(settings.recent().len(), 3);
        (0..100).for_each(|i| settings.remember(Recent { uri: format!("file:///{i}"), page: 0 }));
        assert_eq!(settings.recent().len(), RECENT);
    }
}
