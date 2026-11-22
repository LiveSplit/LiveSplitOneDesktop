//! Native input admission and command, context-menu and dialog bindings.
//!
//! Callers supply the GUI's modifier state; widgets retain shortcut/selection
//! routing. Admission of native events belongs to the windowing backend.
//! Backends retain per-window native interpretation state; widgets and the runner
//! own editing and focus. No process-wide input state or native window is retained.

use crate::{
    interaction::events::{ElementState, Key, KeyEvent, ModifiersState, MouseButton},
    text::editor::EditCommand,
};

/// The backend's secondary-click transition for opening a context menu. Logical
/// secondary buttons include macOS Control-click, translated by its backend.
pub fn context_menu_mouse_requested(state: ElementState, button: MouseButton) -> bool {
    button == MouseButton::Right && state == POPUP_POLICY.context_menu_mouse_state
}

cfg_select! {
    target_os = "windows" => {
        use windows::POPUP_POLICY;
    }
    target_os = "macos" => {
        use macos::POPUP_POLICY;
    }
    _ => {
        use linux::POPUP_POLICY;
    }
}

/// Translate a pressed key through the selected backend's existing editing
/// policy. Read-only content and editable fields share OS word/selection keys.
pub(crate) fn command_for_key(event: &KeyEvent, modifiers: ModifiersState) -> Option<EditCommand> {
    if event.state != ElementState::Pressed {
        return None;
    }

    edit_shortcut(event.logical_key.as_ref(), modifiers).or_else(|| {
        match event.logical_key.as_ref() {
            Key::Named(named) => named_edit_command(named, modifiers),
            _ => None,
        }
    })
}

#[cfg(any(not(target_os = "macos"), test))]
mod control;
#[cfg(target_os = "macos")]
pub(crate) use command_for_key as document_command_for_key;
#[cfg(not(target_os = "macos"))]
pub(crate) use control::document_command_for_key;
mod dialog;
#[cfg(any(not(target_os = "macos"), test))]
mod editing;
#[cfg(any(all(not(target_os = "windows"), not(target_os = "macos")), test))]
mod linux;
#[cfg(any(target_os = "macos", test))]
mod macos;
pub(crate) mod popup;
#[cfg(not(target_os = "macos"))]
mod uninterpreted;
pub(crate) mod wheel;
#[cfg(any(target_os = "windows", test))]
mod windows;

#[cfg(test)]
mod tests;

#[cfg(not(target_os = "macos"))]
pub use control::dialog_key_action;
#[cfg(not(target_os = "macos"))]
pub(crate) use control::{caret_page_distance, edit_shortcut};
pub use dialog::DialogKeyAction;
#[cfg(target_os = "macos")]
pub(crate) use macos::caret_page_distance;
#[cfg(target_os = "macos")]
pub use macos::dialog_key_action;

#[cfg(target_os = "macos")]
pub(crate) use macos::{KeyInterpretation, PointerButtons};
#[cfg(not(target_os = "macos"))]
pub(crate) use uninterpreted::{
    KeyInterpretation, PointerButtons, standard_edit_command, text_input_allowed,
};

// Shortcut handling and additive-selection gestures should follow the
// platform's primary command key instead of sprinkling ad hoc
// Ctrl-or-Super checks throughout the codebase. macOS conventionally uses
// Command for these interactions, while Windows and Linux use Control.
// Centralizing that policy keeps the app's editing behavior consistent.
#[cfg(not(target_os = "macos"))]
pub use control::command_modifier_active;
#[cfg(target_os = "macos")]
pub use macos::command_modifier_active;

cfg_select! {
    target_os = "windows" => {
        pub(crate) use windows::context_menu_requested;
    }
    target_os = "macos" => {
        pub(crate) use macos::context_menu_requested;
    }
    _ => {
        pub(crate) use linux::context_menu_requested;
    }
}

/// Translate a named key through the backend's editing bindings.
#[cfg(not(target_os = "macos"))]
pub(crate) fn named_edit_command(
    key: crate::interaction::events::NamedKey,
    modifiers: ModifiersState,
) -> Option<EditCommand> {
    cfg_select! {
        target_os = "windows" => {
            let policy = windows::EDITING_POLICY;
        }
        _ => {
            let policy = linux::EDITING_POLICY;
        }
    }

    editing::named(key, modifiers, policy)
}
#[cfg(target_os = "macos")]
pub(crate) use macos::{edit_shortcut, named_edit_command, standard_edit_command};
