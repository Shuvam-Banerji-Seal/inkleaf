//! Draws pages on a thread of its own, so the pen never waits for them.

use inkleaf_pdf::{PageImage, PdfFile};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, mpsc};

#[derive(Clone, Copy, Debug)]
pub struct Job {
    pub page: usize,
    /// In pixels per point.
    pub scale: f64,
    pub thumbnail: bool,
}

/// Ends when the sender is dropped. No image means that the page could not be
/// drawn, and that trying again is pointless.
pub fn start(pdf: Arc<PdfFile>) -> (mpsc::Sender<Job>, async_channel::Receiver<(Job, Option<PageImage>)>) {
    let (jobs, todo) = mpsc::channel::<Job>();
    let (done, results) = async_channel::unbounded();
    std::thread::spawn(move || {
        let mut renderer = pdf.renderer();
        for job in todo {
            // A damaged page must not take the others down with it.
            let image = catch_unwind(AssertUnwindSafe(|| renderer.render(job.page, job.scale))).unwrap_or_else(|_| {
                renderer = pdf.renderer();
                None
            });
            if done.send_blocking((job, image)).is_err() {
                break;
            }
        }
    });
    (jobs, results)
}
