//! Keyboard, menu and pointer conventions over normalized input. Native callbacks and text-edit intents have separate owners.

use crate::interaction::events::{ElementState, Key, KeyEvent, MouseButton, NamedKey};

/// Button-like controls claim both Enter and Space, including repeats. Each
/// control decides whether a held key should activate it again.
pub(crate) fn button_activation(event: &KeyEvent) -> bool {
    event.state == ElementState::Pressed
        && matches!(
            event.logical_key.as_ref(),
            Key::Named(NamedKey::Enter) | Key::Character(" ")
        )
}

/// The backend's secondary-click transition for opening a context menu. Logical
/// secondary buttons include macOS Control-click, translated by its backend.
pub fn context_menu_mouse_requested(state: ElementState, button: MouseButton) -> bool {
    button == MouseButton::Right && state == POPUP_POLICY.context_menu_mouse_state
}

#[cfg(any(not(target_os = "macos"), test))]
pub(crate) mod control;
mod dialog;
pub use dialog::DialogKeyAction;
#[cfg(any(all(not(target_os = "windows"), not(target_os = "macos")), test))]
pub(crate) mod linux;
#[cfg(any(target_os = "macos", test))]
pub(crate) mod macos;
pub(crate) mod popup;
pub(crate) mod scroll;
#[cfg(any(target_os = "windows", test))]
pub(crate) mod windows;
#[cfg(not(target_os = "macos"))]
pub use control::{command_modifier_active, dialog_key_action};
#[cfg(target_os = "macos")]
pub use macos::{command_modifier_active, dialog_key_action};
cfg_select! {
    target_os="windows" => {pub(crate) use windows::{context_menu_requested,POPUP_POLICY};}
    target_os="macos" => {pub(crate) use macos::{context_menu_requested,POPUP_POLICY};}
    _ => {pub(crate) use linux::{context_menu_requested,POPUP_POLICY};}
}
