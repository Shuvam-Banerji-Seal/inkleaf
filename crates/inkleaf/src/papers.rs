//! Setting up paper, for a new notebook or for more pages.

use crate::{
    canvas::to_cairo,
    controls::{Swatch, ask_color, select},
    tools::{PATTERNS, SIZES, Tools, rgb},
};
use adw::prelude::*;
use gtk::{cairo, glib};
use inkleaf_core::{A4, Color, Paper, Pattern};
use kurbo::{Affine, Size};
use std::rc::Rc;

const LINE_COLORS: [u32; 6] = [0xa9bbd3, 0xb9b9b9, 0x8fb8a0, 0xd3a9a9, 0xc4b08a, 0x5b6b80];
const SHEET_COLORS: [u32; 6] = [0xffffff, 0xfbf5e4, 0xf1f4ea, 0xeaf1f8, 0x2b2f36, 0x1f3d33];

/// Draws a page of paper with its top left corner at the origin.
fn draw(cr: &cairo::Context, paper: Paper, size: Size, scale: f64) {
    let part = |c: u8| f64::from(c) / 255.0;
    let fill = |c: Color| cr.set_source_rgb(part(c.r), part(c.g), part(c.b));
    fill(paper.sheet);
    cr.rectangle(0.0, 0.0, size.width * scale, size.height * scale);
    let _ = cr.fill_preserve();
    cr.clip();
    cr.transform(to_cairo(Affine::translate((0.0, size.height * scale)) * Affine::scale_non_uniform(scale, -scale)));
    cr.set_line_cap(cairo::LineCap::Round);
    for rule in paper.rules(size) {
        fill(rule.color);
        // Thin lines would vanish when a whole page is shown this small.
        cr.set_line_width(rule.width.max(0.55 / scale * rule.width.min(1.0)));
        for line in rule.lines {
            cr.move_to(line.p0.x, line.p0.y);
            cr.line_to(line.p1.x, line.p1.y);
        }
        let _ = cr.stroke();
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    Notebook,
    /// One more page.
    Page,
    /// Other paper for pages that are there already.
    Change,
}

/// Which pages get other paper.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    This,
    FromHere,
    All,
}

pub struct Answer {
    /// How many pages a new notebook should have.
    pub pages: usize,
    pub scope: Scope,
    /// Go back to the paper that the pages had at first.
    pub original: bool,
}

/// Lets you set up paper and see it at once. The paper itself is left in the
/// tools, where the next use starts from.
pub fn show(parent: &impl IsA<gtk::Widget>, tools: &Rc<Tools>, purpose: Purpose, size: Size, done: impl Fn(Answer) + 'static) {
    let notebook = purpose == Purpose::Notebook;
    let (title, verb) = match purpose {
        Purpose::Notebook => ("New notebook", "Create"),
        Purpose::Page => ("Paper for a new page", "Add page"),
        Purpose::Change => ("Change paper", "Apply"),
    };
    let dialog = adw::Dialog::builder().title(title).content_width(820).content_height(620).build();

    let page = gtk::DrawingArea::builder().hexpand(true).vexpand(true).css_classes(["desk"]).build();
    page.set_draw_func(glib::clone!(
        #[strong]
        tools,
        move |_, cr, w, h| {
            let size = if notebook { tools.page_size() } else { size };
            let (w, h) = (f64::from(w), f64::from(h));
            let scale = ((w - 48.0) / size.width).min((h - 48.0) / size.height).max(0.01);
            let (left, top) = ((w - size.width * scale) / 2.0, (h - size.height * scale) / 2.0);
            for (grow, alpha) in [(6.0, 0.05), (3.0, 0.08), (1.0, 0.12)] {
                cr.set_source_rgba(0.0, 0.0, 0.0, alpha);
                cr.rectangle(left - grow, top - grow + 2.0, size.width * scale + 2.0 * grow, size.height * scale + 2.0 * grow);
                let _ = cr.fill();
            }
            cr.translate(left, top);
            draw(cr, tools.paper.get(), size, scale);
        }
    ));

    let spacing = adw::SpinRow::with_range(1.0, 30.0, 0.5);
    spacing.set_title("Line spacing");
    spacing.set_subtitle("In millimetres");
    spacing.set_digits(1);
    let margin = adw::SwitchRow::builder().title("Margin line").build();
    let tiles = gtk::Grid::builder().row_spacing(4).column_spacing(4).column_homogeneous(true).build();
    let patterns: Vec<(gtk::Button, Pattern)> = PATTERNS
        .iter()
        .enumerate()
        .map(|(i, pattern)| {
            let value = pattern.value;
            let corner = gtk::DrawingArea::builder().content_width(62).content_height(62).can_target(false).build();
            corner.set_draw_func(move |_, cr, _, _| {
                // The top left corner, big enough to tell them apart.
                let zoom = if matches!(value, Pattern::Ruled | Pattern::Cornell | Pattern::Music) { 0.34 } else { 0.62 };
                // Cornell paper only makes sense with its whole frame in view.
                let size = if value == Pattern::Cornell { Size::new(62.0 / zoom, 62.0 / zoom) } else { A4 };
                draw(cr, Paper::new(value), size, zoom);
            });
            let sheet = gtk::Box::builder().halign(gtk::Align::Center).overflow(gtk::Overflow::Hidden).css_classes(["sheet"]).build();
            sheet.append(&corner);
            let tile = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).build();
            tile.append(&sheet);
            tile.append(&gtk::Label::builder().label(pattern.label).css_classes(["caption"]).build());
            let button = gtk::Button::builder().child(&tile).css_classes(["flat", "tile"]).build();
            tiles.attach(&button, (i % 4) as i32, (i / 4) as i32, 1, 1);
            (button, value)
        })
        .collect();

    let swatches = |title: &str, colors: [u32; 6]| {
        let row = adw::ActionRow::builder().title(title).build();
        let all = colors.map(|c| Swatch::new(rgb(c), title));
        let holder = gtk::Box::builder().valign(gtk::Align::Center).build();
        all.iter().for_each(|s| holder.append(&s.button));
        let any = gtk::Button::builder().icon_name("color-select-symbolic").tooltip_text("Any colour…").build();
        any.set_css_classes(&["flat", "circular", "swatch"]);
        holder.append(&any);
        row.add_suffix(&holder);
        (row, all, any)
    };
    let (lines_row, lines, any_line) = swatches("Lines", LINE_COLORS);
    let (sheet_row, sheets, any_sheet) = swatches("Paper", SHEET_COLORS);

    // Shows what is set in the tools.
    let refresh: Rc<dyn Fn()> = Rc::new(glib::clone!(
        #[strong]
        tools,
        #[strong]
        spacing,
        #[strong]
        margin,
        #[strong]
        patterns,
        #[strong]
        lines,
        #[strong]
        sheets,
        #[strong]
        any_line,
        #[strong]
        any_sheet,
        #[strong]
        page,
        move || {
            let paper = tools.paper.get();
            patterns.iter().for_each(|(button, pattern)| select(button, *pattern == paper.pattern));
            lines.iter().for_each(|s| select(&s.button, s.color() == paper.lines));
            sheets.iter().for_each(|s| select(&s.button, s.color() == paper.sheet));
            select(&any_line, lines.iter().all(|s| s.color() != paper.lines));
            select(&any_sheet, sheets.iter().all(|s| s.color() != paper.sheet));
            let (least, most) = paper.pattern.spacing_range();
            spacing.adjustment().configure(paper.spacing.clamp(least, most), least, most, 0.5, 1.0, 0.0);
            spacing.set_sensitive(paper.pattern != Pattern::Plain);
            margin.set_active(paper.margin);
            margin.set_sensitive(paper.pattern.can_have_margin());
            page.queue_draw();
        }
    ));
    let change = {
        let (tools, refresh) = (tools.clone(), refresh.clone());
        Rc::new(move |change: &dyn Fn(Paper) -> Paper| {
            let (old, new) = (tools.paper.get(), change(tools.paper.get()));
            // Showing the paper sets the rows, which ends up here again.
            if old != new {
                tools.paper.set(new);
                refresh();
            }
        })
    };
    for (button, pattern) in patterns {
        let change = change.clone();
        // Another pattern starts with its own spacing, but keeps the colours.
        button.connect_clicked(move |_| {
            change(&|p| if p.pattern == pattern { p } else { Paper { lines: p.lines, sheet: p.sheet, ..Paper::new(pattern) } });
        });
    }
    for swatch in lines {
        let (change, color) = (change.clone(), swatch.color());
        swatch.button.connect_clicked(move |_| change(&|p| Paper { lines: color, ..p }));
    }
    for swatch in sheets {
        let (change, color) = (change.clone(), swatch.color());
        swatch.button.connect_clicked(move |_| change(&|p| Paper { sheet: color, ..p }));
    }
    any_line.connect_clicked(glib::clone!(
        #[strong]
        change,
        #[strong]
        tools,
        move |button| {
            let change = change.clone();
            ask_color(button, tools.paper.get().lines, move |_, lines| change(&|p| Paper { lines, ..p }));
        }
    ));
    any_sheet.connect_clicked(glib::clone!(
        #[strong]
        change,
        #[strong]
        tools,
        move |button| {
            let change = change.clone();
            ask_color(button, tools.paper.get().sheet, move |_, sheet| change(&|p| Paper { sheet, ..p }));
        }
    ));
    refresh();
    spacing.connect_value_notify(glib::clone!(
        #[strong]
        change,
        move |row| {
            let spacing = row.value();
            change(&|p| Paper { spacing, ..p });
        }
    ));
    margin.connect_active_notify(move |row| {
        let margin = row.is_active();
        change(&|p| Paper { margin, ..p });
    });

    let look = adw::PreferencesGroup::new();
    for row in [spacing.upcast_ref::<gtk::Widget>(), margin.upcast_ref(), lines_row.upcast_ref(), sheet_row.upcast_ref()] {
        look.add(row);
    }
    let options = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(18).css_classes(["paper-options"]).build();
    let scope = adw::ComboRow::builder()
        .title("Change")
        .model(&gtk::StringList::new(&["This page", "This page and all after it", "All pages"]))
        .build();
    if purpose == Purpose::Change {
        let group = adw::PreferencesGroup::new();
        group.add(&scope);
        options.append(&group);
    }
    options.append(&tiles);
    options.append(&look);

    let count = adw::SpinRow::with_range(1.0, 300.0, 1.0);
    if notebook {
        let names: Vec<&str> = SIZES.iter().map(|s| s.label).collect();
        let size = adw::ComboRow::builder().title("Size").model(&gtk::StringList::new(&names)).build();
        size.set_selected(SIZES.iter().position(|s| s.id == tools.size.get()).unwrap_or(0) as u32);
        size.connect_selected_notify(glib::clone!(
            #[strong]
            tools,
            #[weak]
            page,
            move |row| {
                if let Some(size) = SIZES.get(row.selected() as usize) {
                    tools.size.set(size.id);
                    page.queue_draw();
                }
            }
        ));
        let landscape = adw::SwitchRow::builder().title("Landscape").active(tools.landscape.get()).build();
        landscape.connect_active_notify(glib::clone!(
            #[strong]
            tools,
            #[weak]
            page,
            move |row| {
                tools.landscape.set(row.is_active());
                page.queue_draw();
            }
        ));
        count.set_title("Pages");
        count.set_subtitle("You can add more at any time");
        let format = adw::PreferencesGroup::new();
        for row in [size.upcast_ref::<gtk::Widget>(), landscape.upcast_ref(), count.upcast_ref()] {
            format.add(row);
        }
        options.append(&format);
    }

    let create = gtk::Button::with_label(verb);
    // Setting all classes at once would take away the one for text.
    create.add_css_class("suggested-action");
    let answer = Rc::new(glib::clone!(
        #[weak]
        dialog,
        // Not every purpose shows these, and then nothing else keeps them.
        #[strong]
        count,
        #[strong]
        scope,
        move |original| {
            dialog.close();
            let scope = [Scope::This, Scope::FromHere, Scope::All][scope.selected().min(2) as usize];
            done(Answer { pages: count.value().round() as usize, scope, original });
        }
    ));
    let header = adw::HeaderBar::new();
    if purpose == Purpose::Change {
        let original = gtk::Button::with_label("Original");
        original.set_tooltip_text(Some("Go back to what the page looked like at first"));
        original.connect_clicked(glib::clone!(
            #[strong]
            answer,
            move |_| answer(true)
        ));
        header.pack_start(&original);
    }
    create.connect_clicked(move |_| answer(false));
    header.pack_end(&create);
    let scroller = gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).width_request(400).child(&options).build();
    let both = gtk::Box::builder().build();
    both.append(&page);
    both.append(&scroller);
    let view = adw::ToolbarView::builder().content(&both).build();
    view.add_top_bar(&header);
    dialog.set_child(Some(&view));
    // So that Enter is all it takes to get the same paper again.
    dialog.set_focus(Some(&create));
    dialog.present(Some(parent));
}
