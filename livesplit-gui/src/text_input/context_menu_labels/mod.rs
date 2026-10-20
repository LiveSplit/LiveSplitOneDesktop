//! Instance-owned text-input menu labels and immutable UI-thread snapshots.
//!
//! Applications supply every label and publish changes before requesting redraws.
//! This module owns no language selection, native window or callbacks. Clones stay
//! on the UI thread; snapshot borrows end before callers paint or invoke other code.

use std::{cell::RefCell, rc::Rc};

use crate::text_input::{TextInputContextMenuAction, TextInputContextMenuLabels};

/// Shared labels for one application's existing and newly opened text-input menus.
/// Snapshots retain their values after replacement; cloning or reading allocates
/// nothing. This handle contains no callbacks or reference to its owning UI.
#[derive(Clone)]
pub struct TextInputContextMenuLabelsHandle(Rc<RefCell<Rc<TextInputContextMenuLabels>>>);

impl TextInputContextMenuLabelsHandle {
    /// Initialize all five caller-supplied labels; no default language is implied.
    pub fn new(labels: TextInputContextMenuLabels) -> Self {
        Self(Rc::new(RefCell::new(Rc::new(labels))))
    }

    /// Publish a complete replacement before refreshing the application's UI.
    /// Existing snapshots remain valid; one allocation holds the replacement.
    pub fn set(&self, labels: TextInputContextMenuLabels) {
        *self.0.borrow_mut() = Rc::new(labels);
    }

    /// Obtain immutable paint inputs without retaining a dynamic borrow across
    /// callbacks. The snapshot and this handle must stay on their UI thread.
    pub fn snapshot(&self) -> Rc<TextInputContextMenuLabels> {
        self.0.borrow().clone()
    }
}

impl TextInputContextMenuLabels {
    pub(crate) fn for_action(&self, action: TextInputContextMenuAction) -> &str {
        match action {
            TextInputContextMenuAction::Cut => &self.cut,
            TextInputContextMenuAction::Copy => &self.copy,
            TextInputContextMenuAction::Paste => &self.paste,
            TextInputContextMenuAction::Delete => &self.delete,
            TextInputContextMenuAction::SelectAll => &self.select_all,
        }
    }
}

/// Opaque caller-owned labels for runtime tests without application localization.
#[cfg(test)]
pub(crate) fn test_context_menu_labels() -> TextInputContextMenuLabelsHandle {
    TextInputContextMenuLabelsHandle::new(TextInputContextMenuLabels {
        cut: "fixture.cut".into(),
        copy: "fixture.copy".into(),
        paste: "fixture.paste".into(),
        delete: "fixture.delete".into(),
        select_all: "fixture.select_all".into(),
    })
}

#[cfg(test)]
mod tests;
