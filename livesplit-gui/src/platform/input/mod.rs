//! Command, context-menu and dialog bindings selected independently of widgets.
//!
//! Callers supply winit modifier state; widgets retain shortcut/selection routing.
//! Backends retain per-window native interpretation state; widgets and the runner
//! own editing and focus. No process-wide input state or native window is retained.

#[cfg(not(target_os = "macos"))]
use crate::text_input::EditCommand;
#[cfg(not(target_os = "macos"))]
use winit::keyboard::{Key, ModifiersState};

#[cfg(any(not(target_os = "macos"), test))]
mod control;
mod dialog;
#[cfg(any(not(target_os = "macos"), test))]
mod editing;
#[cfg(any(all(not(target_os = "windows"), not(target_os = "macos")), test))]
mod linux;
#[cfg(any(target_os = "macos", test))]
mod macos;
#[cfg(not(target_os = "macos"))]
mod portable;
#[cfg(any(target_os = "windows", test))]
mod windows;

#[cfg(test)]
mod tests;

#[cfg(not(target_os = "macos"))]
pub(crate) use control::caret_page_distance;
#[cfg(not(target_os = "macos"))]
pub use control::dialog_key_action;
pub use dialog::DialogKeyAction;
#[cfg(target_os = "macos")]
pub(crate) use macos::caret_page_distance;
#[cfg(target_os = "macos")]
pub use macos::dialog_key_action;

#[cfg(target_os = "macos")]
pub(crate) use macos::{KeyInterpretation, PointerButtons, native_handler};
#[cfg(not(target_os = "macos"))]
pub(crate) use portable::{KeyInterpretation, PointerButtons, native_handler};

// Shortcut handling and additive-selection gestures should follow the
// platform's primary command key instead of sprinkling ad hoc
// Ctrl-or-Super checks throughout the codebase. macOS conventionally uses
// Command for these interactions, while Windows and Linux use Control.
// Centralizing that policy keeps the app's editing behavior consistent.
#[cfg(not(target_os = "macos"))]
pub use control::command_modifier_active;
#[cfg(target_os = "macos")]
pub use macos::command_modifier_active;

#[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
pub(crate) use linux::context_menu_requested;
#[cfg(target_os = "macos")]
pub(crate) use macos::context_menu_requested;
#[cfg(target_os = "windows")]
pub(crate) use windows::context_menu_requested;

#[cfg(not(target_os = "macos"))]
pub(crate) fn edit_shortcut(key: Key<&str>, modifiers: ModifiersState) -> Option<EditCommand> {
    editing::shortcut(key, modifiers, command_modifier_active(modifiers))
}

#[cfg(not(target_os = "macos"))]
pub(crate) use editing::named as named_edit_command;
#[cfg(target_os = "macos")]
pub(crate) use macos::{
    edit_shortcut, named_edit_command, standard_edit_command, text_input_allowed,
};

#[cfg(not(target_os = "macos"))]
pub(crate) fn standard_edit_command(_selector: &str) -> Option<EditCommand> {
    None
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn text_input_allowed(_modifiers: ModifiersState) -> bool {
    // Preserve existing event-text admission, including Windows/Linux AltGr.
    true
}
