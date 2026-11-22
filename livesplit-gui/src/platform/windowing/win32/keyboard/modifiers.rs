//! The modifier keys held now, as input events report them.
//!
//! Key and pointer events carry no modifier state of their own, so before
//! each one the backend compares the keyboard's current modifiers with what
//! it last reported for the window and reports a change first, as winit
//! does. This module owns only reading and comparing that state; which
//! events trigger a check is the message translation's choice.

use crate::{
    interaction::events::ModifiersState,
    platform::windowing::{WindowEvent, win32::keyboard::LayoutCache},
};
use std::cell::{Cell, RefCell};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, VIRTUAL_KEY, VK_CONTROL, VK_LWIN, VK_MENU, VK_RMENU, VK_RWIN, VK_SHIFT,
};

/// The high bit of `GetKeyState`'s result: the key is down.
const KEY_DOWN: u16 = 0x8000;

/// The modifiers held according to `pressed`, which tells whether a virtual
/// key is down. `alt_graph_layout` is whether the right Alt key is AltGr:
/// Windows reports AltGr as Control+Alt, but it types characters rather than
/// modifying shortcuts, so neither is reported while it is held; AltGr itself
/// is, so editing keys do not take an AltGr chord for an unmodified key.
fn from_keys(pressed: impl Fn(VIRTUAL_KEY) -> bool, alt_graph_layout: bool) -> ModifiersState {
    let alt_graph = alt_graph_layout && pressed(VK_RMENU);
    let mut modifiers = ModifiersState::empty();
    modifiers.set(ModifiersState::SHIFT, pressed(VK_SHIFT));
    modifiers.set(ModifiersState::CONTROL, pressed(VK_CONTROL) && !alt_graph);
    modifiers.set(ModifiersState::ALT, pressed(VK_MENU) && !alt_graph);
    modifiers.set(ModifiersState::META, pressed(VK_LWIN) || pressed(VK_RWIN));
    modifiers.set(ModifiersState::ALT_GRAPH, alt_graph);
    modifiers
}

/// The modifiers held as of the message being handled. `GetKeyState` reports
/// the state the thread's input queue had when that message was posted, so it
/// matches the event rather than the moment it is processed.
fn current(layouts: &RefCell<LayoutCache>) -> ModifiersState {
    let alt_graph_layout = layouts.borrow_mut().current().has_alt_graph;

    from_keys(
        |key| {
            // SAFETY: Reads this thread's key state; no pointers involved.
            let state = unsafe { GetKeyState(i32::from(key)) } as u16;
            state & KEY_DOWN != 0
        },
        alt_graph_layout,
    )
}

/// The change event for a window that last reported `reported`, if the held
/// modifiers differ; `reported` is updated to them.
pub(crate) fn changed(
    reported: &Cell<ModifiersState>,
    layouts: &RefCell<LayoutCache>,
) -> Option<WindowEvent> {
    report(reported, current(layouts))
}

/// The event reporting that a window losing focus no longer sees any held
/// modifier; `reported` is reset to match.
///
/// The runner forgets a window's modifiers when it loses focus, so the
/// backend must forget them too. Otherwise a modifier held across a focus
/// round trip compares equal to the stale value when focus returns, no change
/// is reported, and the runner keeps believing nothing is held. winit reports
/// the empty state on every focus loss, whether or not anything was held, and
/// so does this backend, so content sees the same events on both.
pub(crate) fn released(reported: &Cell<ModifiersState>) -> WindowEvent {
    reported.set(ModifiersState::empty());
    WindowEvent::ModifiersChanged(ModifiersState::empty())
}

/// The change event for `modifiers`, if they differ from `reported`, which is
/// updated to them.
fn report(reported: &Cell<ModifiersState>, modifiers: ModifiersState) -> Option<WindowEvent> {
    (reported.replace(modifiers) != modifiers).then_some(WindowEvent::ModifiersChanged(modifiers))
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_LMENU, VK_RCONTROL};

    fn held(keys: &'static [VIRTUAL_KEY]) -> impl Fn(VIRTUAL_KEY) -> bool {
        move |key| keys.contains(&key)
    }

    #[test]
    fn either_windows_key_is_meta_and_generic_keys_map_directly() {
        assert_eq!(from_keys(held(&[]), false), ModifiersState::empty());
        assert_eq!(
            from_keys(held(&[VK_SHIFT, VK_CONTROL]), false),
            ModifiersState::SHIFT | ModifiersState::CONTROL
        );
        assert_eq!(from_keys(held(&[VK_MENU]), false), ModifiersState::ALT);
        assert_eq!(from_keys(held(&[VK_LWIN]), false), ModifiersState::META);
        assert_eq!(from_keys(held(&[VK_RWIN]), false), ModifiersState::META);
    }

    fn modifiers_of(event: Option<WindowEvent>) -> Option<ModifiersState> {
        match event? {
            WindowEvent::ModifiersChanged(modifiers) => Some(modifiers),
            _ => None,
        }
    }

    #[test]
    fn a_modifier_held_across_a_focus_round_trip_is_reported_again() {
        let reported = Cell::new(ModifiersState::empty());
        assert_eq!(
            modifiers_of(report(&reported, ModifiersState::SHIFT)),
            Some(ModifiersState::SHIFT)
        );

        // Losing focus reports the empty state and forgets Shift, so Shift,
        // still held when focus returns, is a change again.
        assert_eq!(
            modifiers_of(Some(released(&reported))),
            Some(ModifiersState::empty())
        );
        assert_eq!(
            modifiers_of(report(&reported, ModifiersState::SHIFT)),
            Some(ModifiersState::SHIFT)
        );

        // An unchanged state is not reported twice.
        assert_eq!(modifiers_of(report(&reported, ModifiersState::SHIFT)), None);
    }

    #[test]
    fn alt_graph_hides_its_control_and_alt_only_on_layouts_with_it() {
        // Windows reports AltGr as Control, Alt and right Alt held.
        let alt_graph = held(&[VK_CONTROL, VK_RCONTROL, VK_MENU, VK_RMENU]);
        assert_eq!(from_keys(&alt_graph, true), ModifiersState::ALT_GRAPH);
        assert_eq!(
            from_keys(&alt_graph, false),
            ModifiersState::CONTROL | ModifiersState::ALT
        );

        // Left Alt with Control stays Control+Alt even on AltGr layouts.
        let control_alt = held(&[VK_CONTROL, VK_MENU, VK_LMENU]);
        assert_eq!(
            from_keys(control_alt, true),
            ModifiersState::CONTROL | ModifiersState::ALT
        );
    }
}
