//! Opening, saving, and asking before anything is lost.

use crate::{
    canvas::Canvas,
    settings::{Recent, Settings},
    text,
    window::Window,
};
use adw::prelude::*;
use gtk::{gio, glib};
use inkleaf_core::{A4, Paper};
use inkleaf_pdf::PdfFile;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
};

/// An open file in its tab.
pub struct Document {
    pub canvas: Canvas,
    pub tab: adw::TabPage,
    /// Nothing for a new notebook.
    source: Option<gio::File>,
    /// Where Save writes. The first time it asks, so that the original is
    /// never overwritten by accident.
    target: RefCell<Option<gio::File>>,
    adding_page: Cell<bool>,
}

fn name_of(file: &gio::File) -> String {
    file.basename().map_or_else(|| file.uri().into(), |n| n.to_string_lossy().into_owned())
}

/// `notes.pdf` becomes `notes-annotated.pdf`.
fn suggested_name(name: &str) -> String {
    if name.to_lowercase().ends_with("-annotated.pdf") {
        return name.into();
    }
    let stem = name.strip_suffix(".pdf").or_else(|| name.strip_suffix(".PDF")).unwrap_or(name);
    format!("{stem}-annotated.pdf")
}

impl Document {
    /// `ours` says that Inkleaf wrote the file, so Save can go on doing so.
    pub fn new(source: Option<gio::File>, ours: bool, canvas: Canvas, tab: adw::TabPage) -> Self {
        let target = RefCell::new(source.clone().filter(|_| ours));
        Self { canvas, tab, source, target, adding_page: Cell::default() }
    }

    fn file(&self) -> Option<gio::File> {
        self.target.borrow().as_ref().or(self.source.as_ref()).cloned()
    }

    /// Puts the file on the start page, with the page it was left at.
    pub fn remember(&self) {
        if let Some(file) = self.file() {
            let settings = Settings::read();
            settings.remember(Recent { uri: file.uri().into(), page: self.canvas.current_page() });
            settings.write();
        }
    }

    fn name(&self) -> String {
        self.file().map_or("New notebook".into(), |f| name_of(&f))
    }

    pub fn is(&self, file: &gio::File) -> bool {
        self.file().is_some_and(|f| f.equal(file))
    }

    /// The file name, with a star if there is something to save.
    pub fn title(&self) -> String {
        format!("{}{}", self.name(), if self.canvas.is_dirty() { "*" } else { "" })
    }

    fn name_to_save_as(&self) -> String {
        match (&*self.target.borrow(), &self.source) {
            (Some(target), _) => name_of(target),
            (None, Some(source)) => suggested_name(&name_of(source)),
            (None, None) => "Notebook.pdf".into(),
        }
    }
}

impl Window {
    fn notify(&self, message: &str) {
        self.toasts.add_toast(adw::Toast::builder().title(glib::markup_escape_text(message)).build());
    }

    fn dialog(&self, title: &str) -> gtk::FileDialog {
        let filter = gtk::FileFilter::new();
        filter.set_name(Some("PDF documents"));
        filter.add_mime_type("application/pdf");
        filter.add_suffix("pdf");
        gtk::FileDialog::builder().title(title).modal(true).default_filter(&filter).build()
    }

    pub async fn open_dialog(self: Rc<Self>) {
        // An error means that the dialog was closed.
        if let Ok(file) = self.dialog("Open a PDF").open_future(Some(&self.window)).await {
            self.open(file).await;
        }
    }

    pub fn open_files(self: &Rc<Self>, files: Vec<gio::File>) {
        glib::spawn_future_local(glib::clone!(
            #[strong(rename_to = this)]
            self,
            async move {
                for file in files {
                    this.open(file).await;
                }
            }
        ));
    }

    async fn open(self: &Rc<Self>, file: gio::File) {
        if let Some(document) = self.document_of(&file) {
            self.show(&document);
            return;
        }
        let name = name_of(&file);
        let data = match file.load_contents_future().await {
            Ok((data, _)) => data.to_vec(),
            Err(e) => return self.notify(&format!("{name} could not be read: {}", e.message())),
        };
        let read = move || {
            let (pdf, ink) = PdfFile::open_to_edit(data)?;
            let papers = pdf.papers();
            Ok::<_, inkleaf_pdf::Error>((pdf, ink, papers))
        };
        // The outer error is a crash while reading a damaged file.
        match gio::spawn_blocking(read).await {
            Ok(Ok((pdf, ink, (notebook, mut prints)))) => {
                // The first notebooks only had it once for all pages.
                if prints.iter().all(Option::is_none) {
                    prints.fill(notebook);
                }
                // Files have the words, and this makes the letters.
                let ink: Vec<_> = ink.into_iter().map(|(page, content)| (page, text::refresh(content))).collect();
                let uri = file.uri();
                let page = Settings::read().recent().iter().find(|r| r.uri == uri).map_or(0, |r| r.page);
                let ours = !ink.is_empty() || notebook.is_some();
                let canvas = Canvas::new(Arc::new(pdf), ink, self.tools.clone());
                canvas.set_prints(notebook, prints);
                canvas.start_at(page);
                self.add_document(Some(file), ours, canvas);
            }
            Ok(Err(e)) => self.notify(&format!("{name}: {e}")),
            Err(_) => self.notify(&format!("{name}: {}", inkleaf_pdf::Error::Invalid)),
        }
    }

    /// Makes a notebook with the paper that is set up in the tools.
    pub fn new_notebook(self: &Rc<Self>, pages: usize) {
        let paper = self.tools.paper.get();
        match PdfFile::notebook(paper, self.tools.page_size(), pages) {
            Ok(pdf) => {
                let canvas = Canvas::new(Arc::new(pdf), vec![], self.tools.clone());
                canvas.set_prints(Some(paper), vec![Some(paper); pages.max(1)]);
                self.add_document(None, false, canvas);
            }
            Err(e) => self.notify(&e.to_string()),
        }
    }

    /// Adds a page at the end, as large as the last one, and shows it if asked.
    pub fn add_page(self: &Rc<Self>, document: Rc<Document>, paper: Paper, show: bool) {
        // A second page would build on the PDF without the first.
        if document.adding_page.replace(true) {
            return;
        }
        glib::spawn_future_local(glib::clone!(
            #[strong(rename_to = this)]
            self,
            async move {
                let pdf = document.canvas.pdf();
                let size = pdf.pages().last().map_or(A4, |p| p.size);
                match gio::spawn_blocking(move || pdf.with_page(paper, size)).await {
                    Ok(Ok(pdf)) => document.canvas.extend(Arc::new(pdf), paper, show),
                    Ok(Err(e)) => this.notify(&format!("No page was added: {e}")),
                    Err(_) => this.notify("No page was added: this PDF could not be changed"),
                }
                document.adding_page.set(false);
                this.refresh();
            }
        ));
    }

    pub fn start_save(self: &Rc<Self>, ask: bool) {
        let Some(document) = self.document() else { return };
        glib::spawn_future_local(glib::clone!(
            #[strong(rename_to = this)]
            self,
            async move {
                this.save(&document, ask).await;
            }
        ));
    }

    /// Whether the file was written.
    async fn save(self: &Rc<Self>, document: &Document, ask: bool) -> bool {
        let known = document.target.borrow().clone().filter(|_| !ask);
        let target = match known {
            Some(target) => target,
            None => {
                let dialog = self.dialog("Save the annotated PDF");
                // New notebooks have no folder yet.
                let documents = || glib::user_special_dir(glib::UserDirectory::Documents).unwrap_or_else(glib::home_dir);
                let folder = document.file().and_then(|f| f.parent()).unwrap_or_else(|| gio::File::for_path(documents()));
                dialog.set_initial_folder(Some(&folder));
                dialog.set_initial_name(Some(&document.name_to_save_as()));
                match dialog.save_future(Some(&self.window)).await {
                    Ok(target) => target,
                    Err(_) => return false,
                }
            }
        };

        // You can go on drawing while this runs.
        let (pdf, annotations, revision) = (document.canvas.pdf(), document.canvas.annotations(), document.canvas.revision());
        let written = gio::spawn_blocking({
            let pdf = pdf.clone();
            move || pdf.with_annotations(&annotations)
        })
        .await;
        let bytes = match written {
            Ok(Ok(bytes)) => bytes,
            Ok(Err(e)) => {
                self.notify(&format!("Not saved: {e}"));
                return false;
            }
            Err(_) => {
                self.notify("Not saved: this PDF could not be written");
                return false;
            }
        };
        // Writes a new file and then swaps it in, so a full disk or a crash
        // leaves the old one whole.
        if let Err((_, e)) = target.replace_contents_future(bytes, None, false, gio::FileCreateFlags::NONE).await {
            self.notify(&format!("Not saved: {}", e.message()));
            return false;
        }
        document.canvas.mark_saved(pdf, revision);
        self.notify(&format!("Saved {}", name_of(&target)));
        document.target.replace(Some(target));
        document.remember();
        self.refresh();
        true
    }

    /// Offers to save if there is something to lose.
    pub async fn may_close(self: &Rc<Self>, document: &Document) -> bool {
        if !document.canvas.is_dirty() {
            return true;
        }
        let dialog = adw::AlertDialog::new(
            Some("Save your annotations?"),
            Some(&format!("What you added to {} will be lost otherwise.", document.name())),
        );
        dialog.add_responses(&[("cancel", "Cancel"), ("discard", "Discard"), ("save", "Save")]);
        dialog.set_response_appearance("discard", adw::ResponseAppearance::Destructive);
        dialog.set_response_appearance("save", adw::ResponseAppearance::Suggested);
        dialog.set_default_response(Some("save"));
        dialog.set_close_response("cancel");
        match dialog.choose_future(Some(&self.window)).await.as_str() {
            "save" => self.save(document, false).await,
            "discard" => true,
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::suggested_name;

    #[test]
    fn the_original_name_is_never_suggested() {
        assert_eq!(suggested_name("notes.pdf"), "notes-annotated.pdf");
        assert_eq!(suggested_name("SCAN.PDF"), "SCAN-annotated.pdf");
        assert_eq!(suggested_name("no ending"), "no ending-annotated.pdf");
        assert_eq!(suggested_name("notes-annotated.pdf"), "notes-annotated.pdf");
    }
}
