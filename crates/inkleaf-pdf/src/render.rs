use hayro::hayro_interpret::{InterpreterSettings, util::TransformExt};
use hayro::hayro_syntax::{Pdf, page::Page};
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{PixmapSettings, RenderCache, RenderSettings};
use kurbo::{Affine, Size};

/// Longest side of a page image in pixels. Graphics cards refuse bigger ones.
const MAX_SIDE: f64 = 8192.0;

#[derive(Clone, Copy, Debug)]
pub struct PageInfo {
    /// Size in points as the page is shown, so after cropping and rotation.
    pub size: Size,
    /// From PDF user space to the shown page, with the origin at the top left.
    pub to_view: Affine,
}

impl PageInfo {
    pub(crate) fn read(page: &Page<'_>) -> Self {
        let (width, height) = page.render_dimensions();
        Self { size: Size::new(width.into(), height.into()), to_view: page.initial_transform(true).to_kurbo() }
    }

    /// Size in pixels of an image of this page. Never empty, and never larger
    /// than graphics cards accept.
    pub fn pixels(&self, scale: f64) -> (u32, u32) {
        let scale = scale.min(MAX_SIDE / self.size.max_side());
        let side = |length: f64| (length * scale).round().clamp(1.0, MAX_SIDE) as u32;
        (side(self.size.width), side(self.size.height))
    }
}

/// Premultiplied RGBA, row by row from the top, without gaps.
pub struct PageImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Draws pages. It keeps fonts and glyphs, so use one for the whole document.
pub struct Renderer<'a> {
    pdf: &'a Pdf,
    cache: RenderCache<'a>,
    settings: InterpreterSettings,
}

impl<'a> Renderer<'a> {
    pub(crate) fn new(pdf: &'a Pdf) -> Self {
        Self { pdf, cache: RenderCache::new(), settings: InterpreterSettings::default() }
    }

    /// Draws a page, including the annotations that are already in the file.
    /// `scale` is in pixels per point.
    pub fn render(&self, page: usize, scale: f64) -> Option<PageImage> {
        let page = self.pdf.pages().get(page)?;
        let info = PageInfo::read(page);
        let (width, height) = info.pixels(scale);
        // Nudged up because hayro rounds the size down.
        let fit = |pixels: u32, points: f64| ((f64::from(pixels) + 0.01) / points) as f32;
        let pixmap = hayro::render(
            page,
            &self.cache,
            &self.settings,
            &RenderSettings::default(),
            &PixmapSettings { x_scale: fit(width, info.size.width), y_scale: fit(height, info.size.height), bg_color: WHITE },
        );
        Some(PageImage { width: pixmap.width().into(), height: pixmap.height().into(), rgba: pixmap.data_as_u8_slice().to_vec() })
    }
}
