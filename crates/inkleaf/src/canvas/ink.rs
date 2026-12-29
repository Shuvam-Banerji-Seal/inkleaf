//! Drawing annotations, by the same steps that `inkleaf-pdf` writes to files.

use adw::prelude::*;
use gtk::{cairo, gdk, glib};
use inkleaf_core::{Blend, Content, Paint, Sheet};
use inkleaf_pdf::PageInfo;
use kurbo::{Affine, BezPath, PathEl};

fn paint(cr: &cairo::Context, paint: &Paint) -> Result<(), cairo::Error> {
    let part = |c: u8| f64::from(c) / 255.0;
    cr.set_source_rgba(part(paint.color.r), part(paint.color.g), part(paint.color.b), paint.opacity);
    cr.set_operator(match paint.blend {
        Blend::Normal => cairo::Operator::Over,
        Blend::Multiply => cairo::Operator::Multiply,
        Blend::Screen => cairo::Operator::Screen,
        Blend::Difference => cairo::Operator::Difference,
    });
    trace(cr, &paint.path);
    match paint.pen {
        None => cr.fill(),
        Some((width, dashed)) => {
            cr.set_line_cap(cairo::LineCap::Round);
            cr.set_line_join(cairo::LineJoin::Round);
            cr.set_line_width(width);
            let dashes = Paint::dashes(width);
            cr.set_dash(if dashed { &dashes } else { &[] }, 0.0);
            cr.stroke()
        }
    }
}

fn trace(cr: &cairo::Context, path: &BezPath) {
    for step in path {
        match step {
            PathEl::MoveTo(p) => cr.move_to(p.x, p.y),
            PathEl::LineTo(p) => cr.line_to(p.x, p.y),
            // There are none of these, but close is better than missing.
            PathEl::QuadTo(a, p) => cr.curve_to(a.x, a.y, a.x, a.y, p.x, p.y),
            PathEl::CurveTo(a, b, p) => cr.curve_to(a.x, a.y, b.x, b.y, p.x, p.y),
            PathEl::ClosePath => cr.close_path(),
        }
    }
}

pub fn to_cairo(transform: Affine) -> cairo::Matrix {
    let [a, b, c, d, e, f] = transform.as_coeffs();
    cairo::Matrix::new(a, b, c, d, e, f)
}

fn paint_steps(cr: &cairo::Context, to_target: Affine, steps: impl Iterator<Item = Paint>) {
    cr.transform(to_cairo(to_target));
    for step in steps {
        if let Err(e) = paint(cr, &step) {
            eprintln!("Something could not be drawn: {e}");
        }
    }
}

/// Draws annotations in PDF user space through `to_target`.
pub fn paint_all<'a>(cr: &cairo::Context, to_target: Affine, contents: impl Iterator<Item = &'a Content>) {
    paint_steps(cr, to_target, contents.flat_map(Content::paints));
}

/// Draws paper by itself. How it goes together with the page is up to the
/// caller.
pub fn paint_sheet(cr: &cairo::Context, to_target: Affine, sheet: &Sheet) {
    paint_steps(cr, to_target, sheet.plain_paints().into_iter());
}

/// Finished annotations as an image, so that a full page is as quick to show
/// as an empty one.
pub struct Picture {
    surface: cairo::ImageSurface,
    texture: Option<gdk::Texture>,
}

impl Picture {
    fn new(info: &PageInfo, scale: f64) -> Option<Self> {
        let (width, height) = info.pixels(scale);
        let surface = cairo::ImageSurface::create(cairo::Format::ARgb32, width as i32, height as i32).ok()?;
        Some(Self { surface, texture: None })
    }

    fn draw(&mut self, info: &PageInfo, draw: impl FnOnce(&cairo::Context, Affine)) {
        let Ok(cr) = cairo::Context::new(&self.surface) else { return };
        let (sx, sy) = (f64::from(self.surface.width()) / info.size.width, f64::from(self.surface.height()) / info.size.height);
        draw(&cr, Affine::scale_non_uniform(sx, sy) * info.to_view);
        self.texture = None;
    }

    pub fn texture(&mut self) -> Option<&gdk::Texture> {
        if self.texture.is_none() {
            self.surface.flush();
            let mut bytes = None;
            self.surface.with_data(|data| bytes = Some(glib::Bytes::from(data))).ok()?;
            // How cairo stores its pixels depends on the processor.
            let format = if cfg!(target_endian = "little") {
                gdk::MemoryFormat::B8g8r8a8Premultiplied
            } else {
                gdk::MemoryFormat::A8r8g8b8Premultiplied
            };
            let (width, height, stride) = (self.surface.width(), self.surface.height(), self.surface.stride() as usize);
            self.texture = Some(gdk::MemoryTexture::new(width, height, format, &bytes?, stride).upcast());
        }
        self.texture.as_ref()
    }
}

/// All finished annotations of one page, at one scale. Paper and the marker
/// are apart, because they blend with the page.
pub struct PageInk {
    pub scale: f64,
    pub paper: Option<(Sheet, Picture)>,
    pub marker: Option<Picture>,
    pub rest: Option<Picture>,
}

impl PageInk {
    pub fn new<'a>(info: &PageInfo, scale: f64, contents: impl Iterator<Item = &'a Content> + Clone) -> Self {
        let picture = |level| {
            let mut contents = contents.clone().filter(move |c| c.level() == level).peekable();
            contents.peek()?;
            let mut picture = Picture::new(info, scale)?;
            picture.draw(info, |cr, there| paint_all(cr, there, contents));
            Some(picture)
        };
        let paper = contents.clone().find_map(|c| if let Content::Sheet(s) = c { Some(s) } else { None }).and_then(|sheet| {
            let mut picture = Picture::new(info, scale)?;
            picture.draw(info, |cr, there| paint_sheet(cr, there, sheet));
            Some((sheet.clone(), picture))
        });
        Self { scale, paper, marker: picture(1), rest: picture(2) }
    }

    /// Adds one annotation on top, without drawing the others again.
    pub fn add(&mut self, info: &PageInfo, content: &Content) {
        let picture = if content.level() == 1 { &mut self.marker } else { &mut self.rest };
        if picture.is_none() {
            *picture = Picture::new(info, self.scale);
        }
        if let Some(picture) = picture {
            picture.draw(info, |cr, there| paint_all(cr, there, std::iter::once(content)));
        }
    }
}
