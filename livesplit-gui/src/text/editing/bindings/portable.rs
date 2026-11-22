//! Text admission on platforms without AppKit key interpretation.

use crate::{interaction::events::ModifiersState, text::editor::EditCommand};

pub(crate) fn standard_edit_command(_selector: &str) -> Option<EditCommand> {
    None
}

pub(crate) fn text_input_allowed(_modifiers: ModifiersState) -> bool {
    // Preserve existing event-text admission, including Windows/Linux AltGr.
    true
}
