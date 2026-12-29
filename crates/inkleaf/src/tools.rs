//! The tools, their options, and how each pen is set up.

use inkleaf_core::{
    A4, Brush, Color, Content, Fill, InkPoint, InkStyle, NodeShape, Paper, Pattern, Route, Shape, Symmetry, Template, Tips,
};
use kurbo::Size;
use std::cell::{Cell, RefCell};

/// Something to pick, with its name in actions.
pub struct Choice<T: 'static> {
    pub value: T,
    pub id: &'static str,
    pub label: &'static str,
    pub hint: &'static str,
    /// The first key is the one from PDF Annotator, if it has the tool.
    pub keys: &'static [&'static str],
}

impl<T> Choice<T> {
    pub fn tooltip(&self) -> String {
        let mut text = self.label.to_string();
        if !self.hint.is_empty() {
            text += &format!(": {}", self.hint);
        }
        let keys: Vec<_> = self.keys.iter().map(|k| k.to_uppercase()).collect();
        if !keys.is_empty() {
            text += &format!(" ({})", keys.join(" or "));
        }
        text
    }
}

const fn choice<T>(value: T, id: &'static str, label: &'static str, hint: &'static str, keys: &'static [&'static str]) -> Choice<T> {
    Choice { value, id, label, hint, keys }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Pan,
    Select,
    Pen,
    Marker,
    Shape,
    Diagram,
    Eraser,
}

/// B is what drawing tablets send for the brush, going by Krita.
pub const TOOLS: [Choice<Tool>; 7] = [
    choice(Tool::Pan, "pan", "Pan", "", &["n"]),
    choice(Tool::Select, "select", "Lasso", "circle ink to move, recolour or copy it", &["s", "u"]),
    choice(Tool::Pen, "pen", "Pen", "", &["p", "b"]),
    choice(Tool::Marker, "marker", "Marker", "", &["m"]),
    choice(Tool::Shape, "shape", "Shapes", "", &[]),
    choice(Tool::Diagram, "diagram", "Diagram", "boxes and lines that stay connected", &["d"]),
    choice(Tool::Eraser, "eraser", "Eraser", "again for the other kind", &["e"]),
];

pub const PENS: [Choice<Brush>; 9] = [
    choice(Brush::Ballpoint, "ballpoint", "Ballpoint", "nearly even lines", &[]),
    choice(Brush::Technical, "technical", "Technical pen", "always the same width", &[]),
    choice(Brush::Felt, "felt", "Felt-tip", "soft and rounded", &[]),
    choice(Brush::Fountain, "fountain", "Fountain pen", "wider the harder you press", &[]),
    choice(Brush::Paintbrush, "brush", "Brush", "from a hair to a broad stroke", &[]),
    choice(Brush::Calligraphy, "calligraphy", "Calligraphy", "thin up, thick down", &[]),
    choice(Brush::Pencil, "pencil", "Pencil", "lets the page shine through", &[]),
    choice(Brush::SoftPencil, "soft-pencil", "Soft pencil", "for shading in layers", &[]),
    choice(Brush::Watercolour, "watercolour", "Watercolour", "thin colour that builds up", &[]),
];

pub const SHAPES: [Choice<Shape>; 4] = [
    choice(Shape::Line, "line", "Line", "Shift for level lines", &["l"]),
    choice(Shape::Arrow, "arrow", "Arrow", "Shift for level lines", &["w"]),
    choice(Shape::Rectangle, "rectangle", "Rectangle", "Shift for squares", &["r"]),
    choice(Shape::Ellipse, "ellipse", "Ellipse", "Shift for circles", &["i"]),
];

/// What the diagram tool adds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Node(NodeShape),
    Connector,
}

/// The first ones are in the strip, and the panel has all of them.
pub const PARTS: [Choice<Part>; 14] = [
    choice(Part::Connector, "connector", "Connector", "drag from one box to another", &["c"]),
    choice(Part::Node(NodeShape::Process), "process", "Step", "", &[]),
    choice(Part::Node(NodeShape::Decision), "decision", "Decision", "", &[]),
    choice(Part::Node(NodeShape::Terminator), "terminator", "Start or end", "", &[]),
    choice(Part::Node(NodeShape::Data), "data", "Data", "", &[]),
    choice(Part::Node(NodeShape::Database), "database", "Database", "", &[]),
    choice(Part::Node(NodeShape::Document), "document", "Document", "", &[]),
    choice(Part::Node(NodeShape::Ellipse), "ellipse", "Ellipse", "", &[]),
    choice(Part::Node(NodeShape::Text), "text", "Text", "", &["t"]),
    choice(Part::Node(NodeShape::Rounded), "rounded", "Rounded box", "", &[]),
    choice(Part::Node(NodeShape::Hexagon), "hexagon", "Preparation", "", &[]),
    choice(Part::Node(NodeShape::Note), "note", "Note", "", &[]),
    choice(Part::Node(NodeShape::Cloud), "cloud", "Cloud", "", &[]),
    choice(Part::Node(NodeShape::Person), "person", "Person", "", &[]),
];
pub const PARTS_AT_HAND: usize = 9;

pub const FILLS: [Choice<Fill>; 3] = [
    choice(Fill::None, "none", "Empty", "", &[]),
    choice(Fill::Light, "light", "Tint", "", &[]),
    choice(Fill::Solid, "solid", "Solid", "", &[]),
];

pub const ROUTES: [Choice<Route>; 3] = [
    choice(Route::Elbow, "elbow", "Corners", "", &[]),
    choice(Route::Straight, "straight", "Straight", "", &[]),
    choice(Route::Curved, "curved", "Curved", "", &[]),
];

pub const TIPS: [Choice<Tips>; 3] = [
    choice(Tips::None, "none", "Line", "without arrows", &[]),
    choice(Tips::End, "end", "Arrow", "", &[]),
    choice(Tips::Both, "both", "Both ends", "", &[]),
];

pub const TEMPLATES: [Choice<Template>; 4] = [
    choice(Template::Flowchart, "flowchart", "Flowchart", "", &[]),
    choice(Template::MindMap, "mind-map", "Mind map", "", &[]),
    choice(Template::OrgChart, "org-chart", "Org chart", "", &[]),
    choice(Template::Timeline, "timeline", "Timeline", "", &[]),
];

/// Colours to start from. All of them can be changed one by one.
pub const PALETTES: [Choice<[u32; 8]>; 6] = [
    choice([0x1a1a1a, 0x7d8590, 0xd3222a, 0xe5700b, 0x178a3a, 0x1f55d6, 0x7a2fc0, 0xffffff], "standard", "Standard", "", &[]),
    choice([0x3b4252, 0x7b88a1, 0xbf616a, 0xd08770, 0xa3be8c, 0x5e81ac, 0xb48ead, 0xeceff4], "nordic", "Nordic", "", &[]),
    choice([0x4a4e69, 0x9a8c98, 0xe5989b, 0xffb4a2, 0x95d5b2, 0x8ecae6, 0xcdb4db, 0xffffff], "soft", "Soft", "", &[]),
    choice([0x2b2118, 0x7f5539, 0x9c2c13, 0xc8761b, 0x606c38, 0x33658a, 0x6d597a, 0xfaedcd], "earth", "Earth", "", &[]),
    choice([0x000000, 0xff0054, 0xff5400, 0xffbd00, 0x00c853, 0x00b0ff, 0x651fff, 0xffffff], "bright", "Bright", "", &[]),
    choice([0x000000, 0xe69f00, 0x56b4e9, 0x009e73, 0xf0e442, 0x0072b2, 0xd55e00, 0xcc79a7], "clear", "Colour-blind safe", "", &[]),
];
const MARKER_COLORS: [u32; 8] = [0xffe34d, 0xa4f09a, 0x9adcff, 0xffb5d2, 0xffcd8a, 0xdac4ff, 0xb8f0e2, 0xdedede];
/// As many as the strip has room for.
pub const MOST_COLORS: usize = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Eraser {
    Strokes,
    Touched,
}

pub const ERASERS: [Choice<Eraser>; 2] =
    [choice(Eraser::Strokes, "strokes", "Whole strokes", "", &[]), choice(Eraser::Touched, "touched", "Only what I touch", "", &[])];

/// How hard you have to press for a wide line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Feel {
    Light,
    Normal,
    Firm,
    /// Every line gets its nominal width.
    Off,
}

pub const FEELS: [Choice<Feel>; 4] = [
    choice(Feel::Light, "light", "Light", "wide lines without pressing hard", &[]),
    choice(Feel::Normal, "normal", "Normal", "", &[]),
    choice(Feel::Firm, "firm", "Firm", "wide lines only when pressing hard", &[]),
    choice(Feel::Off, "off", "Off", "every line has the same width", &[]),
];

impl Feel {
    /// Turns what the pen reports, from 0 to 1, into what the ink gets.
    pub fn apply(self, pressure: f64) -> f64 {
        match self {
            Feel::Light => pressure.max(0.0).sqrt(),
            Feel::Normal => pressure,
            Feel::Firm => pressure.max(0.0).powf(1.7),
            Feel::Off => InkPoint::NO_PRESSURE,
        }
    }
}

pub const SYMMETRIES: [Choice<Symmetry>; 3] = [
    choice(Symmetry::Off, "off", "Off", "", &[]),
    choice(Symmetry::Two, "two", "2 sides", "left and right", &[]),
    choice(Symmetry::Four, "four", "4 sides", "also top and bottom", &[]),
];

pub const PATTERNS: [Choice<Pattern>; 8] = [
    choice(Pattern::Plain, "plain", "Plain", "", &[]),
    choice(Pattern::Ruled, "ruled", "Ruled", "", &[]),
    choice(Pattern::Squared, "squared", "Squared", "", &[]),
    choice(Pattern::Dotted, "dotted", "Dotted", "", &[]),
    choice(Pattern::Millimetre, "millimetre", "Graph", "", &[]),
    choice(Pattern::Isometric, "isometric", "Isometric", "", &[]),
    choice(Pattern::Cornell, "cornell", "Cornell", "", &[]),
    choice(Pattern::Music, "music", "Music", "", &[]),
];

const fn mm(width: f64, height: f64) -> Size {
    Size::new(width * 72.0 / 25.4, height * 72.0 / 25.4)
}

pub const SIZES: [Choice<Size>; 6] = [
    choice(A4, "a4", "A4", "", &[]),
    choice(mm(148.0, 210.0), "a5", "A5", "", &[]),
    choice(mm(297.0, 420.0), "a3", "A3", "", &[]),
    choice(mm(176.0, 250.0), "b5", "B5", "", &[]),
    choice(Size::new(612.0, 792.0), "letter", "Letter", "", &[]),
    choice(mm(190.5, 338.67), "slide", "Slide 16:9", "", &[]),
];

/// The name of a value among its choices.
pub fn id_of<T: PartialEq>(choices: &[Choice<T>], value: T) -> &'static str {
    choices.iter().find(|c| c.value == value).map_or("", |c| c.id)
}

pub fn value_of<T: Copy>(choices: &[Choice<T>], id: &str) -> Option<T> {
    choices.iter().find(|c| c.id == id).map(|c| c.value)
}

pub const fn rgb(hex: u32) -> Color {
    Color { r: (hex >> 16) as u8, g: (hex >> 8) as u8, b: hex as u8 }
}

pub fn hex(c: Color) -> u32 {
    u32::from_be_bytes([0, c.r, c.g, c.b])
}

/// Widths in points.
pub fn widths(brush: Brush) -> [f64; 5] {
    match brush {
        Brush::Marker => [6.0, 10.0, 14.0, 20.0, 28.0],
        Brush::Watercolour => [6.0, 12.0, 20.0, 30.0, 45.0],
        Brush::SoftPencil | Brush::Paintbrush | Brush::Calligraphy => [1.25, 2.0, 3.5, 6.0, 10.0],
        _ => [0.75, 1.25, 2.0, 3.5, 6.0],
    }
}

/// How a pen comes out of the box.
pub fn fresh(brush: Brush) -> InkStyle {
    let width = match brush {
        Brush::Technical => 0.75,
        Brush::Ballpoint | Brush::Fountain | Brush::Pencil => 1.25,
        Brush::Felt => 2.0,
        Brush::Paintbrush | Brush::Calligraphy | Brush::SoftPencil => 3.5,
        Brush::Marker => 14.0,
        Brush::Watercolour => 20.0,
    };
    InkStyle::new(brush, rgb(if brush == Brush::Marker { MARKER_COLORS[0] } else { PALETTES[0].value[0] }), width)
}

/// A pen as text, for the settings: `fountain #d3222a 1.25 1`.
pub fn style_to_text(s: InkStyle) -> String {
    format!("{} #{:06x} {} {}", s.brush.id(), hex(s.color), s.width, s.opacity)
}

pub fn color_from_text(text: &str) -> Option<Color> {
    let digits = text.strip_prefix('#').filter(|t| t.len() == 6)?;
    u32::from_str_radix(digits, 16).ok().map(rgb)
}

pub fn style_from_text(text: &str) -> Option<InkStyle> {
    let mut parts = text.split(' ');
    let (brush, color) = (Brush::from_id(parts.next()?)?, color_from_text(parts.next()?)?);
    let mut number = |low: f64, high: f64| parts.next()?.parse::<f64>().ok().filter(|n| n.is_finite()).map(|n| n.clamp(low, high));
    Some(InkStyle { brush, color, width: number(0.1, 200.0)?, opacity: number(0.05, 1.0)? })
}

/// What the window and every open document share.
pub struct Tools {
    active: Cell<Tool>,
    /// The last tool that leaves ink. Colours and widths are for this one.
    ink: Cell<Tool>,
    pen: Cell<Brush>,
    /// Every pen keeps its own width and opacity, in the order of `Brush::ALL`.
    pens: Cell<[InkStyle; 10]>,
    outline: Cell<InkStyle>,
    shape: Cell<Shape>,
    eraser: Cell<Eraser>,
    /// In pixels.
    pub eraser_radius: Cell<f64>,
    pub feel: Cell<Feel>,
    /// How much to steady the hand, from 0 to 1, and whether to do it.
    pub steady: Cell<f64>,
    pub steady_on: Cell<bool>,
    /// Turn rough shapes into clean ones when the pen is held still.
    pub tidy: Cell<bool>,
    pub snap: Cell<bool>,
    pub symmetry: Cell<Symmetry>,
    /// Add a page to a notebook when its last one gets used.
    pub grow: Cell<bool>,
    /// The paper for new pages and notebooks.
    pub paper: Cell<Paper>,
    pub size: Cell<&'static str>,
    pub landscape: Cell<bool>,
    /// Pens that were set up and saved.
    pub favourites: RefCell<Vec<InkStyle>>,
    pub clipboard: RefCell<Vec<Content>>,
    pub part: Cell<Part>,
    pub fill: Cell<Fill>,
    pub route: Cell<Route>,
    pub tips: Cell<Tips>,
    pub dashed: Cell<bool>,
    /// For the text of diagrams, in points.
    pub text_size: Cell<f64>,
    /// The colours in the strip, for pens and for the marker.
    pub pen_colors: RefCell<Vec<Color>>,
    pub marker_colors: RefCell<Vec<Color>>,
}

impl Default for Tools {
    fn default() -> Self {
        let favourite = |brush, color, width| InkStyle::new(brush, rgb(color), width);
        Self {
            active: Cell::new(Tool::Pen),
            ink: Cell::new(Tool::Pen),
            pen: Cell::new(Brush::Fountain),
            pens: Cell::new(Brush::ALL.map(fresh)),
            outline: Cell::new(InkStyle { width: 2.0, ..fresh(Brush::Technical) }),
            shape: Cell::new(Shape::Arrow),
            eraser: Cell::new(Eraser::Strokes),
            eraser_radius: Cell::new(8.0),
            feel: Cell::new(Feel::Normal),
            steady: Cell::new(0.4),
            steady_on: Cell::new(true),
            tidy: Cell::new(true),
            snap: Cell::new(false),
            symmetry: Cell::new(Symmetry::Off),
            grow: Cell::new(true),
            paper: Cell::new(Paper::new(Pattern::Ruled)),
            size: Cell::new("a4"),
            landscape: Cell::new(false),
            favourites: RefCell::new(vec![
                favourite(Brush::Fountain, 0x1f55d6, 1.25),
                favourite(Brush::Technical, 0x1a1a1a, 0.75),
                favourite(Brush::Felt, 0xd3222a, 2.0),
                favourite(Brush::SoftPencil, 0x1a1a1a, 6.0),
                favourite(Brush::Watercolour, 0x1f55d6, 30.0),
                favourite(Brush::Marker, 0xffe34d, 14.0),
            ]),
            clipboard: RefCell::default(),
            part: Cell::new(Part::Node(NodeShape::Process)),
            fill: Cell::new(Fill::Light),
            route: Cell::new(Route::Elbow),
            tips: Cell::new(Tips::End),
            dashed: Cell::new(false),
            text_size: Cell::new(11.0),
            pen_colors: RefCell::new(PALETTES[0].value.map(rgb).into()),
            marker_colors: RefCell::new(MARKER_COLORS.map(rgb).into()),
        }
    }
}

impl Tools {
    pub fn active(&self) -> Tool {
        self.active.get()
    }

    /// Picking the eraser again switches to the other one, so that a single
    /// button on a tablet reaches both.
    pub fn select(&self, tool: Tool) {
        if tool == Tool::Eraser && self.active.get() == Tool::Eraser {
            self.eraser.set(if self.eraser.get() == Eraser::Strokes { Eraser::Touched } else { Eraser::Strokes });
        }
        self.active.set(tool);
        if matches!(tool, Tool::Pen | Tool::Marker | Tool::Shape | Tool::Diagram) {
            self.ink.set(tool);
        }
    }

    fn brush(&self) -> Brush {
        if self.ink.get() == Tool::Marker { Brush::Marker } else { self.pen.get() }
    }

    pub fn style_of(&self, brush: Brush) -> InkStyle {
        self.pens.get().into_iter().find(|s| s.brush == brush).unwrap_or(fresh(brush))
    }

    /// Shapes and diagrams share a style, apart from the pens.
    fn outlines(&self) -> bool {
        matches!(self.ink.get(), Tool::Shape | Tool::Diagram)
    }

    pub fn diagram_style(&self) -> InkStyle {
        self.outline.get()
    }

    /// The colours for the tool in use.
    pub fn palette(&self) -> &RefCell<Vec<Color>> {
        if self.style().brush.multiplies() { &self.marker_colors } else { &self.pen_colors }
    }

    /// Replaces a colour, or adds one if there is none at this place.
    pub fn set_palette_color(&self, index: usize, color: Color) {
        let mut colors = self.palette().borrow_mut();
        if let Some(old) = colors.get_mut(index) {
            *old = color;
        } else if colors.len() < MOST_COLORS {
            colors.push(color);
        }
    }

    pub fn remove_palette_color(&self, index: usize) {
        let mut colors = self.palette().borrow_mut();
        // One has to be left to pick.
        if colors.len() > 1 && index < colors.len() {
            colors.remove(index);
        }
    }

    pub fn use_palette(&self, colors: [u32; 8]) {
        self.pen_colors.replace(colors.map(rgb).into());
    }

    pub fn set_part(&self, part: Part) {
        self.part.set(part);
        self.select(Tool::Diagram);
    }

    /// The style of the tool that left ink last.
    pub fn style(&self) -> InkStyle {
        if self.outlines() { self.outline.get() } else { self.style_of(self.brush()) }
    }

    /// Changes that style, and picks its tool. So choosing a colour while
    /// erasing goes back to drawing.
    pub fn restyle(&self, change: impl Fn(InkStyle) -> InkStyle) {
        let new = InkStyle { brush: self.style().brush, ..change(self.style()) };
        if self.outlines() {
            self.outline.set(new);
        } else {
            self.put(new);
        }
        self.select(self.ink.get());
    }

    /// The colour is shared by all pens, but not with the marker.
    fn put(&self, new: InkStyle) {
        self.pens.set(self.pens.get().map(|s| match s.brush {
            b if b == new.brush => new,
            b if b.multiplies() || new.brush.multiplies() => s,
            _ => InkStyle { color: new.color, ..s },
        }));
    }

    /// Takes a pen that is all set up.
    pub fn use_style(&self, style: InkStyle) {
        self.put(style);
        if style.brush == Brush::Marker {
            self.select(Tool::Marker);
        } else {
            self.set_pen(style.brush);
        }
    }

    pub fn pen(&self) -> Brush {
        self.pen.get()
    }

    pub fn set_pen(&self, brush: Brush) {
        self.pen.set(brush);
        self.select(Tool::Pen);
    }

    pub fn shape(&self) -> Shape {
        self.shape.get()
    }

    pub fn set_shape(&self, shape: Shape) {
        self.shape.set(shape);
        self.select(Tool::Shape);
    }

    pub fn eraser(&self) -> Eraser {
        self.eraser.get()
    }

    pub fn set_eraser(&self, eraser: Eraser) {
        self.active.set(Tool::Eraser);
        self.eraser.set(eraser);
    }

    /// For the settings: every pen, and then the one for shapes.
    pub fn all_styles(&self) -> Vec<InkStyle> {
        self.pens.get().into_iter().chain([self.outline.get()]).collect()
    }

    pub fn restore_styles(&self, styles: &[InkStyle], pen: Option<Brush>) {
        let count = Brush::ALL.len();
        self.pens.set(self.pens.get().map(|old| styles.iter().take(count).find(|s| s.brush == old.brush).copied().unwrap_or(old)));
        if let Some(outline) = styles.get(count) {
            self.outline.set(*outline);
        }
        if let Some(pen) = pen.filter(|p| !p.multiplies()) {
            self.pen.set(pen);
        }
    }

    /// The size for new pages, turned if asked for.
    pub fn page_size(&self) -> Size {
        let size = value_of(&SIZES, self.size.get()).unwrap_or(A4);
        if self.landscape.get() { Size::new(size.height, size.width) } else { size }
    }

    /// How to steady the hand: while drawing, in pixels, and afterwards, in
    /// points. The first can be felt, so there is little of it at first.
    pub fn steadiness(&self) -> (f64, f64) {
        let amount = if self.steady_on.get() { self.steady.get() } else { 0.0 };
        (14.0 * amount * amount, 1.6 * amount)
    }

    pub fn cursor(&self) -> &'static str {
        match self.active.get() {
            Tool::Pan => "grab",
            Tool::Select | Tool::Pen | Tool::Marker | Tool::Shape | Tool::Diagram => "crosshair",
            // The canvas draws a ring in its real size.
            Tool::Eraser => "none",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pens_share_a_colour_but_keep_their_width() {
        let tools = Tools::default();
        let red = rgb(0xd3222a);
        tools.restyle(|s| InkStyle { color: red, width: 6.0, ..s });
        tools.set_pen(Brush::Technical);
        assert_eq!((tools.style().color, tools.style().width), (red, 0.75));
        tools.set_pen(Brush::Fountain);
        assert_eq!(tools.style().width, 6.0);
        tools.select(Tool::Marker);
        assert_ne!(tools.style().color, red, "the marker has colours of its own");
        tools.restyle(|s| InkStyle { color: rgb(0x9adcff), ..s });
        tools.select(Tool::Pen);
        assert_eq!(tools.style().color, red);
    }

    #[test]
    fn a_colour_ends_erasing() {
        let tools = Tools::default();
        tools.set_shape(Shape::Line);
        tools.select(Tool::Eraser);
        tools.restyle(|s| s);
        assert_eq!(tools.active(), Tool::Shape);
    }

    #[test]
    fn saved_pens_bring_everything() {
        let tools = Tools::default();
        for style in tools.favourites.borrow().clone() {
            tools.use_style(style);
            assert_eq!(tools.style(), style);
            assert_eq!(style_from_text(&style_to_text(style)), Some(style));
        }
        for broken in [
            "",
            "fountain",
            "quill #000000 1 1",
            "fountain 000000 1 1",
            "fountain #00000 1 1",
            "fountain #000000 NaN 1",
            "fountain #000000 1",
        ] {
            assert_eq!(style_from_text(broken), None, "{broken}");
        }
    }

    #[test]
    fn colours_can_be_changed_added_and_removed() {
        let tools = Tools::default();
        let pink = rgb(0xff00aa);
        tools.set_palette_color(2, pink);
        tools.set_palette_color(99, pink);
        assert_eq!((tools.palette().borrow()[2], tools.palette().borrow().len()), (pink, 9));
        (0..20).for_each(|_| tools.set_palette_color(99, pink));
        assert_eq!(tools.palette().borrow().len(), MOST_COLORS);
        tools.select(Tool::Marker);
        assert_eq!(tools.palette().borrow()[0], rgb(MARKER_COLORS[0]), "the marker has its own");
        (0..20).for_each(|_| tools.remove_palette_color(0));
        assert_eq!(tools.palette().borrow().len(), 1);
        tools.select(Tool::Pen);
        tools.use_palette(PALETTES[1].value);
        assert_eq!(tools.palette().borrow().len(), 8);
    }

    #[test]
    fn styles_survive_a_restart() {
        let before = Tools::default();
        before.set_pen(Brush::Pencil);
        before.restyle(|s| InkStyle { width: 3.0, opacity: 0.4, ..s });
        let after = Tools::default();
        after.restore_styles(&before.all_styles(), Some(before.pen()));
        assert_eq!(after.style(), before.style());
        after.restore_styles(&[], Some(Brush::Marker));
        assert_eq!(after.style(), before.style(), "nonsense changes nothing");
    }

    #[test]
    fn the_eraser_key_reaches_both_erasers() {
        let tools = Tools::default();
        tools.select(Tool::Eraser);
        assert_eq!(tools.eraser(), Eraser::Strokes);
        tools.select(Tool::Eraser);
        assert_eq!(tools.eraser(), Eraser::Touched);
        tools.select(Tool::Pen);
        tools.select(Tool::Eraser);
        assert_eq!(tools.eraser(), Eraser::Touched, "coming back keeps the choice");
    }

    #[test]
    fn pressure_keeps_its_range_and_order() {
        for feel in FEELS.iter().map(|f| f.value).filter(|f| *f != Feel::Off) {
            assert_eq!((feel.apply(0.0), feel.apply(1.0)), (0.0, 1.0));
            assert!(feel.apply(0.3) < feel.apply(0.6), "{feel:?}");
        }
        assert!(Feel::Light.apply(0.3) > 0.3 && Feel::Firm.apply(0.3) < 0.3);
        assert_eq!(Feel::Off.apply(0.0), Feel::Off.apply(1.0));
    }

    #[test]
    fn names_and_keys_are_unique_and_match_the_core() {
        assert!(PENS.iter().all(|p| p.id == p.value.id()) && PATTERNS.iter().all(|p| p.id == p.value.id()));
        let mut keys: Vec<_> =
            TOOLS.iter().flat_map(|t| t.keys).chain(SHAPES.iter().flat_map(|s| s.keys)).chain(PARTS.iter().flat_map(|p| p.keys)).collect();
        let count = keys.len();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), count);
    }
}
