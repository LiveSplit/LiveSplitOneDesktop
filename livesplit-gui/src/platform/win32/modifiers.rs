//! The modifier keys held now, as input events report them.
//!
//! Key and pointer events carry no modifier state of their own, so before
//! each one the backend compares the keyboard's current modifiers with what
//! it last reported for the window and reports a change first, as winit
//! does. This module owns only reading and comparing that state; which
//! events trigger a check is the message translation's choice.

use crate::{
    input::ModifiersState,
    platform::{win32::keyboard::LayoutCache, windowing::WindowEvent},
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
/// modifying shortcuts, so neither is reported while it is held.
fn from_keys(pressed: impl Fn(VIRTUAL_KEY) -> bool, alt_graph_layout: bool) -> ModifiersState {
    let alt_graph = alt_graph_layout && pressed(VK_RMENU);
    let mut modifiers = ModifiersState::empty();
    modifiers.set(ModifiersState::SHIFT, pressed(VK_SHIFT));
    modifiers.set(ModifiersState::CONTROL, pressed(VK_CONTROL) && !alt_graph);
    modifiers.set(ModifiersState::ALT, pressed(VK_MENU) && !alt_graph);
    modifiers.set(ModifiersState::META, pressed(VK_LWIN) || pressed(VK_RWIN));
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
    let modifiers = current(layouts);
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

    #[test]
    fn alt_graph_hides_its_control_and_alt_only_on_layouts_with_it() {
        // Windows reports AltGr as Control, Alt and right Alt held.
        let alt_graph = held(&[VK_CONTROL, VK_RCONTROL, VK_MENU, VK_RMENU]);
        assert_eq!(from_keys(&alt_graph, true), ModifiersState::empty());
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
