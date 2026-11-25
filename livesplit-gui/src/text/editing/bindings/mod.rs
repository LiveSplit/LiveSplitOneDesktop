//! Translate normalized key events and native selectors into text editing intentions.

use crate::{
    interaction::events::{ElementState, Key, KeyEvent, ModifiersState, NamedKey},
    text::editor::EditCommand,
};

/// Translate a pressed key through the selected backend's existing editing
/// policy. Read-only content and editable fields share OS word/selection keys.
pub(crate) fn command_for_key(event: &KeyEvent, modifiers: ModifiersState) -> Option<EditCommand> {
    if event.state != ElementState::Pressed {
        return None;
    }

    // Dedicated clipboard keys carry intentions directly, independent of the
    // shortcut modifier selected by the platform.
    if modifiers.is_empty() {
        match event.logical_key {
            Key::Named(NamedKey::Copy) => return Some(EditCommand::Copy),
            Key::Named(NamedKey::Paste) => return Some(EditCommand::Paste),
            _ => {}
        }
    }
    edit_shortcut(event.logical_key.as_ref(), modifiers).or_else(|| {
        match event.logical_key.as_ref() {
            Key::Named(named) => named_edit_command(named, modifiers),
            _ => None,
        }
    })
}

#[cfg(any(not(target_os = "macos"), test))]
pub(crate) mod common;
#[cfg(any(not(target_os = "macos"), test))]
pub(crate) mod control;
#[cfg(any(all(not(target_os = "windows"), not(target_os = "macos")), test))]
pub(crate) mod linux;
#[cfg(any(target_os = "macos", test))]
pub(crate) mod macos;
pub(crate) mod popup;
#[cfg(not(target_os = "macos"))]
mod portable;
#[cfg(any(target_os = "windows", test))]
pub(crate) mod windows;
#[cfg(target_os = "macos")]
pub(crate) use command_for_key as document_command_for_key;
#[cfg(not(target_os = "macos"))]
pub(crate) use control::{caret_page_distance, document_command_for_key, edit_shortcut};
#[cfg(target_os = "macos")]
pub(crate) use macos::{
    caret_page_distance, edit_shortcut, named_edit_command, standard_edit_command,
};
#[cfg(not(target_os = "macos"))]
pub(crate) use portable::{standard_edit_command, text_input_allowed};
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

    common::named(key, modifiers, policy)
}
