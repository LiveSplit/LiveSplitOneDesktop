//! External document batches and logical reopen targeting on the UI thread.
//!
//! Parsing belongs to `document`, replacement decisions to the run workflow and
//! native activation to the GUI backend. Drain batches before window reconciliation,
//! after content borrows end. Active continuations own their remaining paths, so
//! cancellation cannot accidentally advance a batch through a hidden queue.

use crate::{
    app::LiveSplitOne,
    storage::documents::{Kind, OpenRequest, Prepared},
    ui::{
        commands::MessageDialogKind,
        windows::{MAIN_WINDOW_KEY, finish_file_action},
    },
};
use livesplit_gui::{WindowKey, widgets::Update};
use std::{
    error::Error,
    path::{Path, PathBuf},
};

#[cfg(test)]
pub mod tests;

impl LiveSplitOne {
    pub fn enqueue_documents(&mut self, paths: Vec<PathBuf>) {
        if !paths.is_empty() {
            self.pending_documents.push_back(paths.into_iter());
        }
    }

    /// Called at an existing UI boundary, never by scheduling idle frames. Only
    /// path iterators are queued; at most one parsed document awaits a question.
    pub fn process_pending_documents(&mut self) {
        if self.main_window.is_none() {
            self.pending_documents.clear();
            return;
        }

        while !self.pending_documents.is_empty() && !self.has_auxiliary_windows() {
            let Some(mut batch) = self.pending_documents.pop_front() else {
                break;
            };
            let Some(path) = batch.next() else { continue };
            let kind = Kind::for_path(&path);
            let lang = self.ui_state.effective_language();

            match Prepared::read(path.clone(), lang) {
                Ok(document) => self.begin_document_workflow(document, batch),
                Err(error) => self.report_unreadable_document(kind, &path, &*error),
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
        let lang = self.ui_state.effective_language();

        match Prepared::read_as(kind, path.clone(), lang) {
            Ok(document) => self.begin_document_workflow(document, Vec::new().into_iter()),
            Err(error) => self.report_unreadable_document(kind, &path, &*error),
        }
    }

    pub fn report_unreadable_document(&mut self, kind: Kind, path: &Path, error: &dyn Error) {
        self.open_message_dialog(
            MAIN_WINDOW_KEY,
            self.ui_state.resolve(kind.error_title()).to_owned(),
            format!("{}: {error}", path.display()),
            MessageDialogKind::Error,
        );
    }

    pub fn finish_document_open(&mut self, request: OpenRequest) {
        let Some(ready) = request.take() else { return };
        let result = self
            .main_window
            .as_mut()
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
                self.pending_documents.push_front(ready.remaining_files);
            }
        }
    }

    /// Select existing logical content without recreating a timer during exit.
    /// Native code restores visibility/minimization and focuses this target.
    pub fn reopen_target(&self) -> Option<WindowKey> {
        self.main_window.as_ref()?;
        let mut target = MAIN_WINDOW_KEY;

        while let Some(child) = self.owned_windows.get(&target).and_then(|children| {
            children
                .iter()
                .rev()
                .find(|key| self.dialogs.contains_key(key))
        }) {
            target = *child;
        }

        Some(target)
    }
}
