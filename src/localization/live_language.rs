//! Resolved-language publication and read-only handles for one application's UI.
//!
//! Preference policy and Automatic resolution belong to the application. Its sole
//! publisher updates before requesting UI refresh; readers cannot change the
//! language or retain their owning application. All handles stay on the UI thread.

use std::{cell::Cell, rc::Rc};

use livesplit_core::Lang;

/// The application's publisher for its derived effective language.
/// This is not a selection: Automatic and explicit choices remain with the owner.
pub(crate) struct LiveLanguage(LanguageHandle);

impl LiveLanguage {
    /// Allocate once for this application's existing and future readers.
    pub(crate) fn new(lang: Lang) -> Self {
        Self(LanguageHandle(Rc::new(Cell::new(lang))))
    }

    pub(crate) fn get(&self) -> Lang {
        self.0.get()
    }

    /// Publish before window callbacks so live labels agree with new content.
    pub(crate) fn set(&mut self, lang: Lang) {
        self.0.0.set(lang);
    }

    pub(crate) fn reader(&self) -> LanguageHandle {
        self.0.clone()
    }
}

/// Read the originating application's live language without a global lookup.
/// Cloning and reading allocate nothing and hold no borrow across widget callbacks.
#[derive(Clone)]
pub(crate) struct LanguageHandle(Rc<Cell<Lang>>);

impl LanguageHandle {
    pub(crate) fn get(&self) -> Lang {
        self.0.get()
    }
}
