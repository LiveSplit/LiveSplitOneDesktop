//! Explicit popup results delivered to the opener during input dispatch.
//!
//! Values contain no native resources or callbacks. The runner captures source
//! identity before applying closure, then delivers the result to its
//! owner. Live color previews keep their picker open. Widgets match their source
//! even if native focus has already moved.

use crate::{
    PopupSourceId, graphics::color::editing::ColorValue, text::editor::TextInputContextMenuAction,
};

use std::{path::Path, rc::Rc};

/// A committed value, independent of popup lifetime and redraw requests.
/// Menu IDs are local to the mapping captured by the opener when building entries.
#[derive(Clone, Debug, PartialEq)]
pub enum PopupValue {
    /// A menu action's ID. The runner delivers it to the opener of the whole
    /// menu chain, since a submenu's actions belong to its root menu's owner.
    Menu(usize),
    Dropdown(usize),
    /// The index of the suggestion a text field's plain suggestion list
    /// accepted. A list row is not a menu action: it goes to the field that
    /// opened the list, like a dropdown choice. Suggestions with descriptions
    /// open as a menu instead, which reports `Menu` with the same index.
    Suggestion(usize),
    Color(ColorValue),
    /// A custom editor's source-local action. The opener interprets it using
    /// the same mapping it supplied to the panel for this opening.
    Custom(usize),
    /// Local file dropped into an owner-supplied panel control.
    File(Rc<Path>),
    TextInput(TextInputContextMenuAction),
}

/// One result for one source. Retaining it does not retain the popup or its owner.
#[derive(Clone, Debug)]
pub struct PopupResult {
    source: PopupSourceId,
    value: PopupValue,
}

impl PopupResult {
    pub fn new(source: PopupSourceId, value: PopupValue) -> Self {
        Self { source, value }
    }

    /// Ignore results for another control, including one that currently has focus.
    pub fn for_source(&self, source: &PopupSourceId) -> Option<PopupValue> {
        self.source.matches(source).then(|| self.value.clone())
    }
}
