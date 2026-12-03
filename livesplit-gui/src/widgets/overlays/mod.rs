//! Widget-side overlay triggers and requests. The popup consumer owns the displayed surfaces.

pub(crate) mod anchored;
pub(crate) mod link_menu;
pub(crate) mod menu_target;
pub(crate) mod popup_menu;
pub(crate) mod protocol;
pub(crate) mod requests;
pub(crate) mod source;
#[cfg(not(native_text))]
pub(crate) mod text_menu;
pub(crate) mod tooltip;

use crate::{
    graphics::icons::{self, model::IconDefinition},
    text::editing::action::Action,
};

impl Action {
    /// Editable fields and selectable documents use the same artwork for the
    /// same command, even when their labels or editing capabilities differ.
    pub(crate) fn icon(self) -> &'static IconDefinition {
        match self {
            Self::Undo => &icons::ROTATE_CCW_ICON,
            Self::Redo => &icons::ROTATE_CW_ICON,
            Self::Cut => &icons::SCISSORS_ICON,
            Self::Copy => &icons::COPY_ICON,
            Self::Paste => &icons::CLIPBOARD_ICON,
            Self::Delete => &icons::TRASH_ICON,
            Self::SelectAll => &icons::SQUARE_DASHED_ICON,
        }
    }
}
