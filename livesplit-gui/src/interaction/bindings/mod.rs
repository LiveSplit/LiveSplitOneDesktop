//! Keyboard, menu and pointer conventions over normalized input. Native callbacks and text-edit intents have separate owners.

use crate::interaction::events::{
    ElementState, Key, KeyEvent, ModifiersState, MouseButton, NamedKey, Navigation,
};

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
use control::navigation_key;
#[cfg(target_os = "macos")]
use macos::navigation_key;

#[cfg(not(target_os = "macos"))]
pub use control::{command_modifier_active, dialog_key_action};
#[cfg(target_os = "macos")]
pub use macos::{command_modifier_active, dialog_key_action};
cfg_select! {
    target_os="windows" => {pub(crate) use windows::{context_menu_requested,POPUP_POLICY};}
    target_os="macos" => {pub(crate) use macos::{context_menu_requested,POPUP_POLICY};}
    _ => {pub(crate) use linux::{context_menu_requested,POPUP_POLICY};}
}

/// Match only a press. Chromium reserves Command-arrow for the native text
/// editor when it owns the caret. Query focus lazily for those aliases alone.
pub(crate) fn history_key(
    event: &KeyEvent,
    modifiers: ModifiersState,
    editing: impl FnOnce() -> bool,
) -> Option<Navigation> {
    if event.state != ElementState::Pressed {
        return None;
    }
    match (event.logical_key.as_ref(), modifiers) {
        (Key::Named(NamedKey::BrowserBack), mods) if mods.is_empty() => Some(Navigation::Back),
        (Key::Named(NamedKey::BrowserForward), mods) if mods.is_empty() => {
            Some(Navigation::Forward)
        }
        (key, mods) => navigation_key(key, mods, editing),
    }
}

/// WebContentsImpl::HandleMouseEvent activates a side button on release.
pub(crate) fn history_button(state: ElementState, button: MouseButton) -> Option<Navigation> {
    match (state, button) {
        (ElementState::Released, MouseButton::Back) => Some(Navigation::Back),
        (ElementState::Released, MouseButton::Forward) => Some(Navigation::Forward),
        _ => None,
    }
}

#[cfg(test)]
mod navigation_tests {
    use crate::interaction::{
        bindings::{control, history_button, history_key, macos},
        events::{
            ElementState, Key, KeyEvent, ModifiersState as Mods, MouseButton, NamedKey, Navigation,
        },
    };

    #[test]
    fn only_a_horizontal_appkit_swipe_selects_history() {
        assert_eq!(macos::swipe_navigation(1.0, 0.0), Some(Navigation::Back));
        assert_eq!(
            macos::swipe_navigation(-1.0, 0.0),
            Some(Navigation::Forward)
        );
        for (x, y) in [(0.0, 0.0), (0.0, 1.0), (1.0, -1.0)] {
            assert_eq!(macos::swipe_navigation(x, y), None);
        }
    }

    #[test]
    fn hardware_navigation_keys_and_buttons_activate_once_per_click() {
        for (key, button, expected) in [
            (NamedKey::BrowserBack, MouseButton::Back, Navigation::Back),
            (
                NamedKey::BrowserForward,
                MouseButton::Forward,
                Navigation::Forward,
            ),
        ] {
            let mut press = KeyEvent::press_for_tests(key);
            assert_eq!(history_key(&press, Mods::empty(), || false), Some(expected));
            press.state = ElementState::Released;
            assert_eq!(history_key(&press, Mods::empty(), || false), None);
            assert_eq!(history_button(ElementState::Pressed, button), None);
            assert_eq!(
                history_button(ElementState::Released, button),
                Some(expected)
            );
        }
    }

    #[test]
    fn history_aliases_respect_modifiers_and_native_line_editing() {
        for (arrow, bracket, expected) in [
            (NamedKey::ArrowLeft, "[", Navigation::Back),
            (NamedKey::ArrowRight, "]", Navigation::Forward),
        ] {
            let arrow = Key::Named(arrow);
            for modifiers in [Mods::ALT, Mods::ALT_GRAPH] {
                assert_eq!(
                    control::navigation_key(arrow.clone(), modifiers, || true),
                    Some(expected)
                );
            }
            for modifiers in [
                Mods::empty(),
                Mods::ALT | Mods::SHIFT,
                Mods::ALT | Mods::CONTROL,
            ] {
                assert_eq!(
                    control::navigation_key(arrow.clone(), modifiers, || false),
                    None
                );
            }

            assert_eq!(
                macos::navigation_key(Key::Character(bracket), Mods::META, || true),
                Some(expected)
            );
            assert_eq!(
                macos::navigation_key(arrow.clone(), Mods::META, || false),
                Some(expected)
            );
            assert_eq!(
                macos::navigation_key(arrow.clone(), Mods::META, || true),
                None
            );
            assert_eq!(
                macos::navigation_key(arrow, Mods::META | Mods::SHIFT, || false),
                None
            );
        }
    }
}
