//! External document batches and logical reopen targeting on the UI thread.
//!
//! Parsing belongs to `document`, replacement decisions to the run workflow and
//! native activation to the GUI backend. Drain batches before window reconciliation,
//! after content borrows end. Active continuations own their remaining paths, so
//! cancellation cannot accidentally advance a batch through a hidden queue.

use crate::{
    app::LiveSplitOne,
    storage::documents::{Kind, OpenError, OpenRequest, Prepared},
    ui::{
        document_errors,
        windows::{MAIN_WINDOW_KEY, finish_file_action},
    },
};
use livesplit_gui::{WindowKey, widgets::Update};
use std::path::{Path, PathBuf};

#[cfg(test)]
pub mod tests;

impl LiveSplitOne {
    pub fn enqueue_documents(&mut self, paths: Vec<PathBuf>) {
        if !paths.is_empty() {
            self.pending.documents.push_back(paths.into_iter());
        }
    }

    /// Called at an existing UI boundary, never by scheduling idle frames. Only
    /// path iterators are queued; at most one parsed document awaits a question.
    pub fn process_pending_documents(&mut self) {
        if self.windows.main().is_none() {
            self.pending.documents.clear();
            return;
        }

        while !self.pending.documents.is_empty() && !self.has_auxiliary_windows() {
            let Some(mut batch) = self.pending.documents.pop_front() else {
                break;
            };
            let Some(path) = batch.next() else { continue };
            let kind = Kind::for_path(&path);

            match Prepared::read(path.clone()) {
                Ok(document) => self.begin_document_workflow(document, batch),
                Err(error) => self.report_unreadable_document(kind, &path, &error),
            }
        }
    }

    /// Open a file chosen by path or selected from the document history. It goes through the
    /// same validation and replacement workflow as a file the system hands
    /// over: the file is read first, so a moved or broken file reports its
    /// error without asking about unsaved changes, and the questions then act
    /// on the content that was read. The menu command supplies its kind,
    /// so its extension is not consulted.
    pub fn open_document(&mut self, kind: Kind, path: PathBuf) {
        match Prepared::read_as(kind, path.clone()) {
            Ok(document) => self.begin_document_workflow(document, Vec::new().into_iter()),
            Err(error) => self.report_unreadable_document(kind, &path, &error),
        }
    }

    pub fn report_unreadable_document(&mut self, kind: Kind, path: &Path, error: &OpenError) {
        let lang = self.ui_state.effective_language();
        self.open_error(
            MAIN_WINDOW_KEY,
            document_errors::open_failed_title(kind),
            format!(
                "{}: {}",
                path.display(),
                document_errors::open_error_text(error, lang)
            ),
        );
    }

    pub fn finish_document_open(&mut self, request: OpenRequest) {
        let Some(ready) = request.take() else { return };
        let result = self
            .windows
            .main_mut()
            .map(|window| window.apply_document(ready.document))
            .unwrap_or(Ok(false.into()));
        let succeeded = finish_file_action(result, |command| {
            self.global_redraw_requested |= self.apply_update(Update::redraw_with(command));
        });

        if succeeded {
            self.global_redraw_requested = true;

            if !ready.remaining_files.as_slice().is_empty() {
                // Finish this delivery before later independent OS deliveries.
                // No recursion is needed when several files open synchronously.
                self.pending.documents.push_front(ready.remaining_files);
            }
        }
    }

    /// Select existing logical content without recreating a timer during exit.
    /// Native code restores visibility/minimization and focuses this target.
    pub fn reopen_target(&self) -> Option<WindowKey> {
        self.windows.main()?;
        let mut target = MAIN_WINDOW_KEY;

        while let Some(child) = self.windows.newest_dialog_of(target) {
            target = child;
        }

        Some(target)
    }
}
