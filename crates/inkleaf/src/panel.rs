//! The panel on the right: everything there is to adjust about the tool in
//! use, your own pens and colours, and help for sketching.

use crate::{
    controls::{Swatch, ask_color, part_picture, sample, sample_width, select, toggle, wave},
    tools::{Choice, FEELS, FILLS, MOST_COLORS, PALETTES, PARTS, PENS, ROUTES, SYMMETRIES, TEMPLATES, TIPS, Tool, Tools, hex},
};
use adw::prelude::*;
use gtk::{gio, glib};
use inkleaf_core::{Brush, Color, Content, InkStyle};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

/// Something that is on or off.
type Setting = fn(&Tools) -> &Cell<bool>;

/// A slider with its name and value above it.
#[derive(Clone)]
struct Slider {
    widget: gtk::Box,
    value: gtk::Label,
    scale: gtk::Scale,
    /// Set while the value is shown and not chosen.
    showing: Rc<Cell<bool>>,
}

impl Slider {
    fn new(name: &str, range: (f64, f64), changed: impl Fn(&gtk::Scale, f64) + 'static) -> Self {
        let value = gtk::Label::builder().css_classes(["numeric", "dim-label"]).build();
        let head = gtk::Box::builder().build();
        head.append(&gtk::Label::builder().label(name).hexpand(true).xalign(0.0).build());
        head.append(&value);
        let scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, range.0, range.1, (range.1 - range.0) / 100.0);
        let showing = Rc::new(Cell::new(false));
        scale.connect_value_changed(glib::clone!(
            #[strong]
            showing,
            move |scale| {
                if !showing.get() {
                    changed(scale, scale.value());
                }
            }
        ));
        let widget = gtk::Box::builder().orientation(gtk::Orientation::Vertical).css_classes(["slider"]).build();
        widget.append(&head);
        widget.append(&scale);
        Self { widget, value, scale, showing }
    }

    /// A slider that sets a value in the tools.
    fn of(name: &str, range: (f64, f64), tools: &Rc<Tools>, set: impl Fn(&Tools, f64) + 'static) -> Self {
        Self::new(
            name,
            range,
            glib::clone!(
                #[strong]
                tools,
                move |scale, v| {
                    set(&tools, v);
                    let _ = scale.activate_action("win.refresh", None);
                }
            ),
        )
    }

    fn show(&self, position: f64, text: &str) {
        self.showing.set(true);
        self.scale.set_value(position);
        self.showing.set(false);
        self.value.set_label(text);
    }
}

pub struct Panel {
    pub widget: gtk::ScrolledWindow,
    tools: Rc<Tools>,
    name: gtk::Label,
    preview: gtk::DrawingArea,
    width: Slider,
    opacity: Slider,
    steady: Slider,
    eraser: Slider,
    text_size: Slider,
    /// Only for pens, and only for diagrams.
    for_pens: Vec<gtk::Box>,
    for_diagrams: gtk::Box,
    colors: gtk::FlowBox,
    shown_colors: RefCell<Vec<Color>>,
    add_color: gtk::Button,
    saved: gtk::FlowBox,
    /// What `saved` shows, to build it again only when it changed.
    shown: RefCell<Vec<InkStyle>>,
    switches: Vec<(adw::SwitchRow, Setting)>,
}

fn heading(text: &str) -> gtk::Label {
    gtk::Label::builder().label(text).xalign(0.0).hexpand(true).css_classes(["heading"]).build()
}

fn column(children: &[&gtk::Widget]) -> gtk::Box {
    let all = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(10).build();
    children.iter().for_each(|c| all.append(*c));
    all
}

/// A heading with something at its end.
fn heading_with(text: &str, end: &[&gtk::Widget]) -> gtk::Box {
    let head = gtk::Box::builder().build();
    head.append(&heading(text));
    end.iter().for_each(|w| head.append(*w));
    head
}

/// Buttons side by side, of which one is picked.
fn segments<T>(choices: &[Choice<T>], action: &str) -> gtk::Box {
    let all = gtk::Box::builder().homogeneous(true).css_classes(["linked"]).build();
    for choice in choices {
        let button = toggle(choice, action);
        button.remove_css_class("flat");
        button.set_label(choice.label);
        all.append(&button);
    }
    all
}

fn tiles(class: &str, columns: u32) -> gtk::FlowBox {
    gtk::FlowBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .min_children_per_line(columns)
        .max_children_per_line(columns)
        .homogeneous(true)
        .css_classes([class])
        .build()
}

/// Something in a grid with a small button to remove it.
fn removable(child: &impl IsA<gtk::Widget>, action: &str, index: usize) -> gtk::Overlay {
    let remove = gtk::Button::builder()
        .icon_name("window-close-symbolic")
        .tooltip_text("Remove")
        .action_name(action)
        .action_target(&(index as u32).to_variant())
        .halign(gtk::Align::End)
        .valign(gtk::Align::Start)
        .focus_on_click(false)
        .css_classes(["circular", "remove"])
        .build();
    let tile = gtk::Overlay::builder().child(child).build();
    tile.add_overlay(&remove);
    tile
}

fn add_button(tooltip: &str) -> gtk::Button {
    let button = gtk::Button::builder().icon_name("list-add-symbolic").tooltip_text(tooltip).focus_on_click(false).build();
    button.set_css_classes(&["flat", "circular"]);
    button
}

impl Panel {
    pub fn new(tools: Rc<Tools>) -> Self {
        let name = heading("");
        let preview = gtk::DrawingArea::builder().content_height(84).css_classes(["paper"]).build();
        preview.set_draw_func(glib::clone!(
            #[strong]
            tools,
            move |_, cr, w, h| {
                let style = tools.style();
                let stroke = wave(InkStyle { width: style.width.min(40.0), ..style }, f64::from(w), f64::from(h));
                let upright = kurbo::Affine::translate((0.0, f64::from(h))) * kurbo::Affine::scale_non_uniform(1.0, -1.0);
                crate::canvas::paint_all(cr, upright, std::iter::once(&Content::Ink(stroke)));
            }
        ));
        // Small widths get more of the slider, since they matter more.
        let width = Slider::new("Width", (0.5, 7.5), |scale, v| {
            let _ = scale.activate_action("win.width", Some(&((v * v * 20.0).round() / 20.0).to_variant()));
        });
        let opacity = Slider::new("Opacity", (5.0, 100.0), |scale, v| {
            let _ = scale.activate_action("win.opacity", Some(&(v.round() / 100.0).to_variant()));
        });

        // Diagrams
        let kinds = tiles("kinds", 5);
        for part in &PARTS {
            let button = toggle(part, "win.part");
            button.set_child(Some(&part_picture(part.value, 32, 24)));
            kinds.append(&button);
        }
        let templates = tiles("kinds", 2);
        templates.set_row_spacing(6);
        templates.set_column_spacing(6);
        for template in &TEMPLATES {
            let button = gtk::Button::with_label(template.label);
            button.set_action_target_value(Some(&template.id.to_variant()));
            button.set_action_name(Some("win.template"));
            button.set_focus_on_click(false);
            templates.append(&button);
        }
        let text_size = Slider::new("Text size", (6.0, 36.0), |scale, v| {
            let _ = scale.activate_action("win.text-size", Some(&v.round().to_variant()));
        });
        let dashed = gtk::CheckButton::builder().label("Dashed").action_name("win.dashed").focus_on_click(false).build();
        let for_diagrams = column(&[
            heading("Add").upcast_ref(),
            kinds.upcast_ref(),
            heading("Start with").upcast_ref(),
            templates.upcast_ref(),
            heading("Boxes").upcast_ref(),
            segments(&FILLS, "win.fill").upcast_ref(),
            text_size.widget.upcast_ref(),
            heading_with("Connectors", &[dashed.upcast_ref()]).upcast_ref(),
            segments(&ROUTES, "win.route").upcast_ref(),
            segments(&TIPS, "win.tips").upcast_ref(),
        ]);

        // Colours
        let add_color = add_button("Add a colour");
        add_color.connect_clicked(glib::clone!(
            #[strong]
            tools,
            move |button| {
                ask_color(button, tools.style().color, |button, color| {
                    let _ = button.activate_action("win.palette-set", Some(&(u32::MAX, hex(color)).to_variant()));
                });
            }
        ));
        let ready_made = gio::Menu::new();
        for palette in &PALETTES {
            ready_made.append(Some(palette.label), Some(&format!("win.palette::{}", palette.id)));
        }
        let ready_made =
            gtk::MenuButton::builder().icon_name("view-more-symbolic").tooltip_text("Ready-made palettes").menu_model(&ready_made).build();
        ready_made.add_css_class("flat");
        let colors = tiles("palette-colors", 5);
        let colors_part =
            column(&[heading_with("Colours", &[add_color.upcast_ref(), ready_made.upcast_ref()]).upcast_ref(), colors.upcast_ref()]);

        // Pens
        let save = add_button("Save the pen as it is now");
        save.set_action_name(Some("win.save-pen"));
        let saved = tiles("paper", 4);
        let steady = Slider::of("Steady hand", (0.0, 100.0), &tools, |t, v| {
            t.steady.set(v / 100.0);
            t.steady_on.set(v >= 0.5);
        });
        let eraser = Slider::of("Eraser size", (3.0, 40.0), &tools, |t, v| t.eraser_radius.set(v.round()));
        let looks = column(&[preview.upcast_ref(), steady.widget.upcast_ref(), opacity.widget.upcast_ref()]);
        let pens = column(&[
            heading_with("My pens", &[save.upcast_ref()]).upcast_ref(),
            saved.upcast_ref(),
            heading("Pressure").upcast_ref(),
            segments(&FEELS, "win.pressure").upcast_ref(),
            eraser.widget.upcast_ref(),
            heading("Symmetry").upcast_ref(),
            segments(&SYMMETRIES, "win.symmetry").upcast_ref(),
        ]);

        let helpers = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build();
        let rows: [(&str, &str, Setting); 3] = [
            ("Tidy shapes", "Hold still after drawing one", |t| &t.tidy),
            ("Snap to grid", "For shapes and diagrams", |t| &t.snap),
            ("Endless notebook", "Always one empty page ahead", |t| &t.grow),
        ];
        let switches = rows.map(|(title, subtitle, cell)| {
            let row = adw::SwitchRow::builder().title(title).subtitle(subtitle).build();
            row.connect_active_notify(glib::clone!(
                #[strong]
                tools,
                move |row| cell(&tools).set(row.is_active())
            ));
            helpers.append(&row);
            (row, cell)
        });

        let all = column(&[
            name.upcast_ref(),
            looks.upcast_ref(),
            width.widget.upcast_ref(),
            for_diagrams.upcast_ref(),
            colors_part.upcast_ref(),
            pens.upcast_ref(),
            helpers.upcast_ref(),
        ]);
        all.set_spacing(14);
        all.add_css_class("panel");
        let widget = gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).child(&all).build();
        Self {
            widget,
            tools,
            name,
            preview,
            width,
            opacity,
            steady,
            eraser,
            text_size,
            for_pens: vec![looks, pens],
            for_diagrams,
            colors,
            shown_colors: RefCell::default(),
            add_color,
            saved,
            shown: RefCell::default(),
            switches: switches.into(),
        }
    }

    /// `parts` says whether parts of a diagram are selected.
    pub fn refresh(&self, parts: bool) {
        let style = self.tools.style();
        let diagram = parts || self.tools.active() == Tool::Diagram;
        self.for_diagrams.set_visible(diagram);
        self.for_pens.iter().for_each(|w| w.set_visible(!diagram));
        let label = match (self.tools.active(), style.brush) {
            _ if diagram => "Diagram",
            (Tool::Shape, _) => "Shapes",
            (_, Brush::Marker) => "Marker",
            _ => PENS.iter().find(|p| p.value == style.brush).map_or("Pen", |p| p.label),
        };
        self.name.set_label(label);
        self.preview.queue_draw();
        self.width.show(style.width.sqrt(), &format!("{} pt", (style.width * 100.0).round() / 100.0));
        self.opacity.show(style.opacity * 100.0, &format!("{:.0} %", style.opacity * 100.0));
        let steady = if self.tools.steady_on.get() { self.tools.steady.get() * 100.0 } else { 0.0 };
        self.steady.show(steady, &if steady < 0.5 { "Off".into() } else { format!("{steady:.0} %") });
        let eraser = self.tools.eraser_radius.get();
        self.eraser.show(eraser, &format!("{:.0} px", eraser * 2.0));
        let text_size = self.tools.text_size.get();
        self.text_size.show(text_size, &format!("{text_size:.0} pt"));
        for (row, cell) in &self.switches {
            row.set_active(cell(&self.tools).get());
        }

        let colors = self.tools.palette().borrow().clone();
        self.add_color.set_sensitive(colors.len() < MOST_COLORS);
        if *self.shown_colors.borrow() != colors {
            self.build_colors(&colors);
            self.shown_colors.replace(colors);
        }
        let saved = self.tools.favourites.borrow().clone();
        if *self.shown.borrow() != saved {
            self.build_saved(&saved);
            self.shown.replace(saved.clone());
        }
        for (i, pen) in saved.iter().enumerate() {
            if let Some(child) = self.saved.child_at_index(i as i32) {
                select(&child, *pen == style && matches!(self.tools.active(), Tool::Pen | Tool::Marker));
            }
        }
    }

    /// Here a click changes the colour, since picking one is for the strip.
    fn build_colors(&self, colors: &[Color]) {
        self.colors.remove_all();
        for (i, color) in colors.iter().copied().enumerate() {
            let swatch = Swatch::new(color, "Change this colour");
            swatch.button.connect_clicked(move |button| {
                ask_color(button, color, move |button, new| {
                    let _ = button.activate_action("win.palette-set", Some(&(i as u32, hex(new)).to_variant()));
                });
            });
            self.colors.append(&removable(&swatch.button, "win.palette-remove", i));
        }
    }

    fn build_saved(&self, pens: &[InkStyle]) {
        self.saved.remove_all();
        for (i, pen) in pens.iter().copied().enumerate() {
            let label = PENS.iter().find(|p| p.value == pen.brush).map_or("Marker", |p| p.label);
            let button = gtk::Button::builder()
                .child(&sample(40, 30, move |_, w, h| wave(InkStyle { width: sample_width(pen), ..pen }, w, h)))
                .tooltip_text(format!("{label}, {} pt", pen.width))
                .action_name("win.use-pen")
                .action_target(&(i as u32).to_variant())
                .focus_on_click(false)
                .css_classes(["flat"])
                .build();
            self.saved.append(&removable(&button, "win.remove-pen", i));
        }
    }
}
