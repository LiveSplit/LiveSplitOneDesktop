//! Explicit UI-thread kill-buffer storage, independent of the system clipboard.
//!
//! A caller shares one handle across its application's controllers. There is no
//! global state, native service or retained field; only the most recent nonempty
//! kill is stored. Borrows end before editing so callbacks cannot reenter storage.
//! The single-entry contract follows the default described by Apple's text system:
//! https://developer.apple.com/library/archive/documentation/Cocoa/Conceptual/EventOverview/TextDefaultsBindings/TextDefaultsBindings.html

use crate::text::editor::{TextInput, normalize_paste_text};
use std::{cell::RefCell, rc::Rc};

/// A single-entry, caller-owned kill buffer. Clone to share within one UI session;
/// separate default instances cannot exchange text. Contents are never logged.
#[derive(Clone, Default)]
pub struct KillBuffer(Rc<RefCell<String>>);

impl KillBuffer {
    pub(crate) fn capture(&self, text: &str) {
        let mut buffer = self.0.borrow_mut();
        buffer.clear();
        buffer.push_str(text);
    }

    /// Replace the selection using the field's paste normalization and undo path.
    /// Empty storage and active composition leave the field unchanged. Allocation
    /// is bounded by the stored text and happens only for an actual yank request.
    pub fn yank_into(&self, input: &mut TextInput) -> bool {
        if input.has_active_preedit() {
            return false;
        }

        let text = normalize_paste_text(&self.0.borrow(), input.is_multiline());

        if text.is_empty() {
            return false;
        }

        input.replace_selection(&text);
        true
    }
}
