//! The modifier keys held now, as input events report them.
//!
//! Pointer events carry no modifier state of their own, so before each one
//! the backend compares the keyboard's current modifiers with what it last
//! reported for the window and reports a change first, as winit does. This
//! module owns only reading and comparing that state; which events trigger a
//! check is the message translation's choice.

use crate::{input::ModifiersState, platform::windowing::WindowEvent};
use std::cell::Cell;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, VIRTUAL_KEY, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
};

/// The high bit of `GetKeyState`'s result: the key is down.
const KEY_DOWN: u16 = 0x8000;

/// The modifiers held according to `pressed`, which tells whether a virtual
/// key is down.
///
/// TODO: AltGr is reported as Control and Alt, because telling it apart needs
/// the keyboard layout, which the backend does not read yet. winit drops both
/// while the right Alt key of an AltGr layout is down; do the same once the
/// keyboard translation knows the layout.
fn from_keys(pressed: impl Fn(VIRTUAL_KEY) -> bool) -> ModifiersState {
    let mut modifiers = ModifiersState::empty();
    modifiers.set(ModifiersState::SHIFT, pressed(VK_SHIFT));
    modifiers.set(ModifiersState::CONTROL, pressed(VK_CONTROL));
    modifiers.set(ModifiersState::ALT, pressed(VK_MENU));
    modifiers.set(ModifiersState::META, pressed(VK_LWIN) || pressed(VK_RWIN));
    modifiers
}

/// The modifiers held as of the message being handled. `GetKeyState` reports
/// the state the thread's input queue had when that message was posted, so it
/// matches the event rather than the moment it is processed.
fn current() -> ModifiersState {
    from_keys(|key| {
        // SAFETY: Reads this thread's key state; no pointers involved.
        let state = unsafe { GetKeyState(i32::from(key)) } as u16;
        state & KEY_DOWN != 0
    })
}

/// The change event for a window that last reported `reported`, if the held
/// modifiers differ; `reported` is updated to them.
pub(crate) fn changed(reported: &Cell<ModifiersState>) -> Option<WindowEvent> {
    let modifiers = current();
    (reported.replace(modifiers) != modifiers).then_some(WindowEvent::ModifiersChanged(modifiers))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn either_windows_key_is_meta_and_generic_keys_map_directly() {
        let held = |keys: &'static [VIRTUAL_KEY]| move |key| keys.contains(&key);

        assert_eq!(from_keys(held(&[])), ModifiersState::empty());
        assert_eq!(
            from_keys(held(&[VK_SHIFT, VK_CONTROL])),
            ModifiersState::SHIFT | ModifiersState::CONTROL
        );
        assert_eq!(from_keys(held(&[VK_MENU])), ModifiersState::ALT);
        assert_eq!(from_keys(held(&[VK_LWIN])), ModifiersState::META);
        assert_eq!(from_keys(held(&[VK_RWIN])), ModifiersState::META);
    }
}
