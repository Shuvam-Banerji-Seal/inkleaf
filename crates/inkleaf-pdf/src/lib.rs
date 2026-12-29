//! Reading, drawing and saving PDF files.
//!
//! `hayro` draws the pages and `lopdf` writes the file. Neither shows up in
//! this crate's interface, so either can be replaced without touching the app.

mod load;
mod paper;
mod render;
mod save;

pub use load::PlacedInk;
pub use render::{PageImage, PageInfo, Renderer};

use hayro::hayro_syntax::{LoadPdfError, Pdf};
use inkleaf_core::{Annotation, Paper};
use kurbo::Size;
use std::sync::Arc;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("this PDF needs a password, which isn't supported yet")]
    Encrypted,
    #[error("this file isn't a PDF, or it is damaged")]
    Invalid,
    #[error("this PDF has no pages")]
    Empty,
    #[error("the PDF could not be written: {0}")]
    Write(#[from] lopdf::Error),
    #[error("the PDF could not be written: its pages are listed in an unusual way")]
    PagesDiffer,
}

/// An opened PDF. It never changes: annotations are kept apart, and saving
/// makes a new file from the original and the annotations.
pub struct PdfFile {
    data: Arc<Vec<u8>>,
    pdf: Pdf,
    pages: Vec<PageInfo>,
}

impl PdfFile {
    pub fn open(data: Vec<u8>) -> Result<Self, Error> {
        let data = Arc::new(data);
        let pdf = Pdf::new(data.clone()).map_err(|e| match e {
            LoadPdfError::Decryption(_) => Error::Encrypted,
            LoadPdfError::Invalid => Error::Invalid,
        })?;
        let pages: Vec<_> = pdf.pages().iter().map(PageInfo::read).collect();
        if pages.is_empty() {
            return Err(Error::Empty);
        }
        Ok(Self { data, pdf, pages })
    }

    /// Opens a PDF and takes out the ink that Inkleaf put there, with the page
    /// of each stroke, so that it can be edited again.
    pub fn open_to_edit(data: Vec<u8>) -> Result<(Self, PlacedInk), Error> {
        let whole = Self::open(data)?;
        if let Some((data, ink)) = load::take_out_ink(&whole.data)
            && let Ok(without) = Self::open(data)
            && without.pages.len() == whole.pages.len()
        {
            return Ok((without, ink));
        }
        // Then the ink is part of the page, like that of other apps.
        Ok((whole, vec![]))
    }

    /// A new PDF to write in.
    pub fn notebook(paper: Paper, size: Size, pages: usize) -> Result<Self, Error> {
        Self::open(paper::notebook(paper, size, pages.max(1))?)
    }

    /// The paper of a notebook, which other PDFs don't have, and the paper of
    /// every page that was made by Inkleaf.
    pub fn papers(&self) -> (Option<Paper>, Vec<Option<Paper>>) {
        let (notebook, mut pages) = paper::of(&self.data);
        pages.resize(self.pages.len(), None);
        (notebook, pages)
    }

    /// This PDF with one more page at its end.
    pub fn with_page(&self, paper: Paper, size: Size) -> Result<Self, Error> {
        let new = Self::open(paper::append(&self.data, paper, size)?)?;
        if new.pages.len() == self.pages.len() + 1 { Ok(new) } else { Err(Error::PagesDiffer) }
    }

    pub fn pages(&self) -> &[PageInfo] {
        &self.pages
    }

    pub fn renderer(&self) -> Renderer<'_> {
        Renderer::new(&self.pdf)
    }

    /// The bytes of a new PDF: the original, untouched, followed by the
    /// annotations. Checked to open again before it is returned.
    pub fn with_annotations<'a>(&self, annotations: impl IntoIterator<Item = &'a Annotation>) -> Result<Vec<u8>, Error> {
        let bytes = save::append(&self.data, self.pages.len(), annotations)?;
        match PdfFile::open(bytes.clone()) {
            Ok(new) if new.pages.len() == self.pages.len() => Ok(bytes),
            _ => Err(Error::PagesDiffer),
        }
    }
}
