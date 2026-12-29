//! Tools, their options, colours and widths, each one tap away. The same card
//! floats above the page and opens under the pen as the quick palette.

use crate::{
    canvas::paint_all,
    text,
    tools::{Choice, ERASERS, PARTS, PARTS_AT_HAND, PENS, Part, SHAPES, TOOLS, Tool, Tools, hex, widths},
};
use gtk::{gdk, glib, prelude::*};
use inkleaf_core::{Brush, Color, Connector, Content, End, Fill, InkStyle, Node, NodeId, NodeShape, Route, Stroke, Tips};
use kurbo::{Affine, Point, Size};
use std::{
    cell::{Cell, RefCell},
    f64::consts::TAU,
    rc::Rc,
};

pub fn to_rgba(c: Color) -> gdk::RGBA {
    gdk::RGBA::new(f32::from(c.r) / 255.0, f32::from(c.g) / 255.0, f32::from(c.b) / 255.0, 1.0)
}

pub fn from_rgba(c: gdk::RGBA) -> Color {
    let byte = |v: f32| (v * 255.0).round() as u8;
    Color { r: byte(c.red()), g: byte(c.green()), b: byte(c.blue()) }
}

pub fn separator() -> gtk::Separator {
    gtk::Separator::new(gtk::Orientation::Vertical)
}

/// A button that leaves the focus on the page, where the keys belong.
pub fn icon_button(icon: &str, tooltip: &str, action: &str) -> gtk::Button {
    let button = gtk::Button::builder().icon_name(icon).tooltip_text(tooltip).focus_on_click(false).css_classes(["flat"]).build();
    button.set_detailed_action_name(action);
    button
}

pub fn toggle<T>(choice: &Choice<T>, action: &str) -> gtk::ToggleButton {
    gtk::ToggleButton::builder()
        .tooltip_text(choice.tooltip())
        .action_name(action)
        .action_target(&choice.id.to_variant())
        .focus_on_click(false)
        .css_classes(["flat"])
        .build()
}

/// A small drawing, made by the code that draws on pages. So it shows what the
/// tool really does. `content` gets the colour of the text around it.
pub fn picture(width: i32, height: i32, content: impl Fn(Color, f64, f64) -> Content + 'static) -> gtk::DrawingArea {
    let area = gtk::DrawingArea::builder().content_width(width).content_height(height).can_target(false).build();
    area.set_valign(gtk::Align::Center);
    area.set_halign(gtk::Align::Center);
    area.set_draw_func(move |area, cr, w, h| {
        let (w, h) = (f64::from(w), f64::from(h));
        // Up is up on a page.
        let upright = Affine::translate((0.0, h)) * Affine::scale_non_uniform(1.0, -1.0);
        paint_all(cr, upright, std::iter::once(&content(from_rgba(area.color()), w, h)));
    });
    area
}

pub fn sample(width: i32, height: i32, stroke: impl Fn(Color, f64, f64) -> Stroke + 'static) -> gtk::DrawingArea {
    picture(width, height, move |color, w, h| Content::Ink(stroke(color, w, h)))
}

/// What a part of a diagram looks like.
pub fn part_picture(part: Part, width: i32, height: i32) -> gtk::DrawingArea {
    picture(width, height, move |color, w, h| {
        let (middle, turn) = (Point::new(w / 2.0, h / 2.0), 0.0);
        match part {
            Part::Connector => {
                let (from, to) = (End::free(Point::new(2.0, 4.0)), End::free(Point::new(w - 2.0, h - 4.0)));
                let mut line =
                    Connector { from, to, route: Route::Elbow, tips: Tips::End, dashed: false, color, width: 1.4, turn, label: None };
                line.settle(|_| None);
                Content::Connector(line)
            }
            Part::Node(shape) => {
                let narrow = if shape == NodeShape::Person { 0.45 } else { 1.0 };
                let size = Size::new((w - 3.0) * narrow, h - if narrow < 1.0 { 3.0 } else { 6.0 });
                let node = Node { id: NodeId(0), shape, center: middle, size, turn, color, width: 1.4, fill: Fill::None, label: None };
                Content::Node(if shape == NodeShape::Text { text::write(node, "Ab", h * 0.62) } else { node })
            }
        }
    })
}

/// Lets you pick any colour, and then runs an action with it.
pub fn ask_color(button: &gtk::Button, start: Color, run: impl FnOnce(&gtk::Button, Color) + 'static) {
    let dialog = gtk::ColorDialog::builder().with_alpha(false).title("Colour").build();
    let window = button.root().and_downcast::<gtk::Window>();
    let (button, choice) = (button.clone(), dialog.choose_rgba_future(window.as_ref(), Some(&to_rgba(start))));
    glib::spawn_future_local(async move {
        // An error means that the dialog was closed.
        if let Ok(color) = choice.await {
            run(&button, from_rgba(color));
        }
    });
}

/// A wave that is pressed hardest in the middle.
pub fn wave(style: InkStyle, w: f64, h: f64) -> Stroke {
    let mut stroke = Stroke::new(style);
    let inset = 3.0 + style.width / 2.0;
    for i in 0..=60 {
        let t = f64::from(i) / 60.0;
        let at = Point::new(inset + t * (w - 2.0 * inset), h / 2.0 + (t * TAU).sin() * (h - 2.0 * inset).max(0.0) * 0.4);
        stroke.push(at, 0.5 - 0.5 * (t * TAU).cos());
    }
    stroke
}

fn dash(style: InkStyle, w: f64, h: f64) -> Stroke {
    let mut stroke = Stroke::new(style);
    let inset = style.width / 2.0 + 1.0;
    stroke.push(Point::new(inset, h / 2.0), 0.5);
    stroke.push(Point::new((w - inset).max(inset), h / 2.0), 0.5);
    stroke
}

/// How wide to draw a sample, since some are wider than there is room for.
pub fn sample_width(style: InkStyle) -> f64 {
    let widest = widths(style.brush)[4];
    (style.width * 8.4 / widest).clamp(1.0, 11.0)
}

pub fn select(widget: &impl IsA<gtk::Widget>, selected: bool) {
    if selected {
        widget.add_css_class("selected");
    } else {
        widget.remove_css_class("selected");
    }
}

/// A round button in a colour, which it shows and gives to its action.
#[derive(Clone)]
pub struct Swatch {
    pub button: gtk::Button,
    color: Rc<Cell<Color>>,
}

impl Swatch {
    pub fn new(first: Color, tooltip: &str) -> Self {
        let color = Rc::new(Cell::new(first));
        let dot = gtk::DrawingArea::builder()
            .content_width(20)
            .content_height(20)
            .halign(gtk::Align::Center)
            .valign(gtk::Align::Center)
            .can_target(false)
            .css_classes(["dot"])
            .build();
        dot.set_draw_func(glib::clone!(
            #[strong]
            color,
            move |_, cr, w, h| {
                let c = to_rgba(color.get());
                let (x, y) = (f64::from(w) / 2.0, f64::from(h) / 2.0);
                cr.arc(x, y, x.min(y) - 1.0, 0.0, TAU);
                cr.set_source_rgb(c.red().into(), c.green().into(), c.blue().into());
                let _ = cr.fill_preserve();
                // Keeps black visible on dark, and white on light.
                cr.set_source_rgba(0.5, 0.5, 0.5, 0.8);
                cr.set_line_width(1.0);
                let _ = cr.stroke();
            }
        ));
        let button = gtk::Button::builder()
            .child(&dot)
            .tooltip_text(tooltip)
            .focus_on_click(false)
            .css_classes(["flat", "circular", "swatch"])
            .build();
        Self { button, color }
    }

    pub fn color(&self) -> Color {
        self.color.get()
    }
}

fn row() -> gtk::Box {
    gtk::Box::builder().spacing(3).halign(gtk::Align::Center).build()
}

/// The card with all controls. `refresh` shows what is set in the tools.
pub struct Controls {
    pub widget: gtk::Box,
    /// The upper row, with room for more buttons at its end.
    pub tools_row: gtk::Box,
    tools: Rc<Tools>,
    options: gtk::Stack,
    options_shown: gtk::Revealer,
    swatch_row: gtk::Box,
    swatches: RefCell<Vec<Swatch>>,
    widths: Vec<(gtk::Button, gtk::DrawingArea)>,
    custom: gtk::Button,
}

impl Controls {
    pub fn new(tools: Rc<Tools>) -> Self {
        let tools_row = row();
        for tool in &TOOLS {
            let button = toggle(tool, "win.tool");
            button.set_icon_name(&format!("inkleaf-{}-symbolic", tool.id));
            button.add_css_class("circular");
            tools_row.append(&button);
        }

        let options = gtk::Stack::builder()
            .transition_type(gtk::StackTransitionType::Crossfade)
            .hhomogeneous(false)
            .interpolate_size(true)
            .css_classes(["options"])
            .build();
        let pens = row();
        for pen in &PENS {
            let button = toggle(pen, "win.pen");
            let brush = pen.value;
            button.set_child(Some(&sample(24, 22, move |color, w, h| wave(InkStyle::new(brush, color, 2.8), w, h))));
            pens.append(&button);
        }
        let shapes = row();
        for shape in &SHAPES {
            let button = toggle(shape, "win.shape");
            let value = shape.value;
            button.set_child(Some(&sample(22, 20, move |color, w, h| {
                value.stroke(InkStyle::new(Brush::Technical, color, 1.6), Point::new(2.0, 4.0), Point::new(w - 2.0, h - 4.0))
            })));
            shapes.append(&button);
        }
        let erasers = row();
        for eraser in &ERASERS {
            let button = toggle(eraser, "win.eraser");
            button.set_label(eraser.label);
            button.add_css_class("text");
            erasers.append(&button);
        }
        let parts = row();
        for part in &PARTS[..PARTS_AT_HAND] {
            let button = toggle(part, "win.part");
            button.set_child(Some(&part_picture(part.value, 24, 20)));
            parts.append(&button);
        }
        let selected = row();
        for (icon, tooltip, action) in [
            ("inkleaf-duplicate-symbolic", "Duplicate (Ctrl+D)", "win.duplicate"),
            ("edit-copy-symbolic", "Copy (Ctrl+C)", "win.copy"),
            ("edit-paste-symbolic", "Paste (Ctrl+V)", "win.paste"),
            ("user-trash-symbolic", "Delete (Del)", "win.delete"),
        ] {
            selected.append(&icon_button(icon, tooltip, action));
        }
        for (name, page) in [("pen", &pens), ("shape", &shapes), ("diagram", &parts), ("eraser", &erasers), ("select", &selected)] {
            options.add_named(page, Some(name));
        }
        let with_separator = row();
        with_separator.append(&separator());
        with_separator.append(&options);
        let options_shown =
            gtk::Revealer::builder().transition_type(gtk::RevealerTransitionType::SlideRight).child(&with_separator).build();
        tools_row.append(&options_shown);

        let looks_row = row();
        let swatch_row = row();
        looks_row.append(&swatch_row);
        let custom = gtk::Button::builder()
            .icon_name("color-select-symbolic")
            .tooltip_text("Any colour…")
            .focus_on_click(false)
            .css_classes(["flat", "circular", "swatch"])
            .build();
        custom.connect_clicked(glib::clone!(
            #[strong]
            tools,
            move |button| {
                ask_color(button, tools.style().color, |button, color| {
                    let _ = button.activate_action("win.color", Some(&hex(color).to_variant()));
                });
            }
        ));
        looks_row.append(&custom);
        looks_row.append(&separator());

        let width_buttons = [0, 1, 2, 3, 4].map(|i| {
            let area = sample(
                24,
                20,
                glib::clone!(
                    #[strong]
                    tools,
                    move |color, w, h| {
                        let brush = tools.style().brush;
                        let width = sample_width(InkStyle::new(brush, color, widths(brush)[i]));
                        dash(InkStyle::new(Brush::Technical, color, width), w, h)
                    }
                ),
            );
            let button = gtk::Button::builder().child(&area).focus_on_click(false).css_classes(["flat", "width"]).build();
            button.set_action_name(Some("win.width"));
            looks_row.append(&button);
            (button, area)
        });

        looks_row.append(&separator());
        let steady = gtk::ToggleButton::builder()
            .icon_name("inkleaf-steady-symbolic")
            .tooltip_text("Steady hand: smooth lines when you write (Y)")
            .action_name("win.steady")
            .focus_on_click(false)
            .css_classes(["flat", "circular"])
            .build();
        looks_row.append(&steady);

        let widget = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(4).css_classes(["controls"]).build();
        widget.append(&tools_row);
        widget.append(&looks_row);
        let controls = Self {
            widget,
            tools_row,
            tools,
            options,
            options_shown,
            swatch_row,
            swatches: RefCell::default(),
            widths: width_buttons.into(),
            custom,
        };
        controls.refresh();
        controls
    }

    pub fn refresh(&self) {
        let options = match self.tools.active() {
            Tool::Pen => Some("pen"),
            Tool::Shape => Some("shape"),
            Tool::Diagram => Some("diagram"),
            Tool::Eraser => Some("eraser"),
            Tool::Select => Some("select"),
            Tool::Pan | Tool::Marker => None,
        };
        if let Some(name) = options {
            self.options.set_visible_child_name(name);
        }
        self.options_shown.set_reveal_child(options.is_some());

        let style = self.tools.style();
        let colors = self.tools.palette().borrow().clone();
        if self.swatches.borrow().iter().map(Swatch::color).ne(colors.iter().copied()) {
            self.show_colors(&colors);
        }
        for swatch in self.swatches.borrow().iter() {
            select(&swatch.button, swatch.color() == style.color);
        }
        select(&self.custom, !colors.contains(&style.color));
        for ((button, area), width) in self.widths.iter().zip(widths(style.brush)) {
            area.queue_draw();
            button.set_action_target_value(Some(&width.to_variant()));
            button.set_tooltip_text(Some(&format!("{width} pt")));
            select(button, width == style.width);
        }
    }
}

impl Controls {
    fn show_colors(&self, colors: &[Color]) {
        while let Some(old) = self.swatch_row.first_child() {
            self.swatch_row.remove(&old);
        }
        let swatches = colors.iter().enumerate().map(|(i, color)| {
            let (color, index) = (*color, i as u32);
            let swatch = Swatch::new(color, "Right-click or hold to change this colour");
            swatch.button.set_action_name(Some("win.color"));
            swatch.button.set_action_target_value(Some(&hex(color).to_variant()));
            let change = move |button: &gtk::Button| {
                ask_color(button, color, move |button, new| {
                    let _ = button.activate_action("win.palette-set", Some(&(index, hex(new)).to_variant()));
                });
            };
            let click = gtk::GestureClick::builder().button(gdk::BUTTON_SECONDARY).build();
            let button = swatch.button.downgrade();
            click.connect_pressed(move |_, _, _, _| {
                button.upgrade().iter().for_each(change);
            });
            let hold = gtk::GestureLongPress::new();
            let button = swatch.button.downgrade();
            hold.connect_pressed(move |hold, _, _| {
                hold.set_state(gtk::EventSequenceState::Claimed);
                button.upgrade().iter().for_each(change);
            });
            swatch.button.add_controller(click);
            swatch.button.add_controller(hold);
            self.swatch_row.append(&swatch.button);
            swatch
        });
        let swatches = swatches.collect();
        self.swatches.replace(swatches);
    }
}

/// Ready-made pens or markers on a piece of paper: a column for each colour, a
/// row for each width.
pub struct Presets {
    pub widget: gtk::Grid,
    tool: Tool,
    buttons: RefCell<Vec<(gtk::Button, Color, f64)>>,
}

impl Presets {
    /// `tool` is the pen or the marker.
    pub fn new(tool: Tool) -> Self {
        let widget = gtk::Grid::builder().column_homogeneous(true).row_spacing(2).css_classes(["paper"]).build();
        Self { widget, tool, buttons: RefCell::default() }
    }

    fn build(&self, colors: &[Color]) {
        while let Some(old) = self.widget.first_child() {
            self.widget.remove(&old);
        }
        let brush = if self.tool == Tool::Marker { Brush::Marker } else { Brush::Fountain };
        let mut buttons = Vec::new();
        for (column, color) in colors.iter().copied().enumerate() {
            for (row, width) in widths(brush).into_iter().enumerate() {
                let style = InkStyle::new(brush, color, width);
                let area = sample(20, 20, move |_, w, h| dash(InkStyle { width: sample_width(style), ..style }, w, h));
                let button = gtk::Button::builder()
                    .child(&area)
                    .tooltip_text(format!("{width} pt"))
                    .hexpand(true)
                    .focus_on_click(false)
                    .css_classes(["flat", "width"])
                    .action_name("win.preset")
                    .action_target(&(self.tool == Tool::Marker, hex(color), width).to_variant())
                    .build();
                self.widget.attach(&button, column as i32, row as i32, 1, 1);
                buttons.push((button, color, width));
            }
        }
        self.buttons.replace(buttons);
    }

    pub fn refresh(&self, tools: &Tools) {
        let palette = if self.tool == Tool::Marker { &tools.marker_colors } else { &tools.pen_colors };
        // White ink wouldn't show here, and there is no room for more.
        let colors: Vec<Color> = palette.borrow().iter().copied().filter(|c| hex(*c) != 0xffffff).take(7).collect();
        let rows = widths(Brush::Marker).len();
        if self.buttons.borrow().iter().step_by(rows).map(|(_, color, _)| *color).ne(colors.iter().copied()) {
            self.build(&colors);
        }
        let style = tools.style();
        for (button, color, width) in self.buttons.borrow().iter() {
            select(button, tools.active() == self.tool && *color == style.color && *width == style.width);
        }
    }
}
