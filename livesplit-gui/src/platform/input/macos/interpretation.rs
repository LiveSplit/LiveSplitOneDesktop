//! Per-window ownership of an AppKit-interpreted key and its editing commands.
//!
//! Winit calls standard_key_binding during interpretKeyEvents, then emits the
//! companion pressed KeyboardInput from the same keyDown. Buffer intentions until
//! that press supplies repeat state and modifiers; never execute both routes.
//! Each native window owns this state, so teardown also discards queued commands.

use crate::{platform::input::macos::standard_edit_command, text_input::EditCommand};
use std::collections::VecDeque;
use winit::event::{ElementState, KeyEvent};

#[derive(Default)]
pub(crate) struct KeyInterpretation {
    pending: bool,
    // A customized DefaultKeyBinding.dict binding can contain several selectors.
    // Retain capacity between presses; ordinary typing allocates nothing here.
    commands: VecDeque<EditCommand>,
}

impl KeyInterpretation {
    /// Unknown selectors (including noop:) still own the press. Falling back to
    /// the raw key would undo a user's native remapping. No field text is stored.
    pub(crate) fn record(&mut self, selector: &str) {
        self.pending = true;

        if let Some(command) = standard_edit_command(selector) {
            self.commands.push_back(command);
        }
    }

    /// Claim only the real pressed companion, leaving releases and synthetic
    /// focus-repair events alone. Winit's view.rs key_down always emits this press
    /// after do_command_by_selector sets forward_key_to_app; an IME-consumed key
    /// never produces that selector callback. No timer or timestamp is needed.
    /// https://github.com/CryZe/winit/blob/82625ad06cef7be85a886ecb2d3a8b08178b9267/winit-appkit/src/view.rs#L420-L516
    ///
    /// The caller must drain commands before beginning another press. Applying a
    /// command may remove the native window, which drops any remaining commands.
    pub(crate) fn begin_key(&mut self, event: &KeyEvent, synthetic: bool) -> bool {
        if synthetic || event.state != ElementState::Pressed {
            return false;
        }

        std::mem::take(&mut self.pending)
    }

    pub(crate) fn pop_command(&mut self) -> Option<EditCommand> {
        self.commands.pop_front()
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        platform::input::macos::interpretation::KeyInterpretation,
        text_input::{Deletion, EditCommand, TextInputField, controller_without_clipboard},
    };
    use winit::{
        event::{ElementState, KeyEvent},
        keyboard::{Key, KeyLocation, NamedKey, NativeKeyCode, PhysicalKey},
    };

    fn key(state: ElementState, repeat: bool) -> KeyEvent {
        KeyEvent {
            physical_key: PhysicalKey::Unidentified(NativeKeyCode::Unidentified),
            logical_key: Key::Named(NamedKey::Backspace),
            text: None,
            location: KeyLocation::Standard,
            state,
            repeat,
            text_with_all_modifiers: None,
            key_without_modifiers: Key::Named(NamedKey::Backspace),
        }
    }

    #[test]
    fn interpreted_delete_and_repeat_execute_once_each() {
        let mut native = KeyInterpretation::default();
        let mut controller = controller_without_clipboard();
        let mut fields = [TextInputField::new((), "abcd".into(), false)];
        fields[0].input.set_caret(4, false);

        for repeat in [false, true] {
            native.record("deleteBackward:");
            let event = key(ElementState::Pressed, repeat);

            if native.begin_key(&event, false) {
                while let Some(command) = native.pop_command() {
                    controller.apply_edit_command(&mut fields, &[], command);
                }
            } else {
                controller.handle_keyboard_input(&mut fields, &[], &event);
            }

            assert!(!native.begin_key(&key(ElementState::Released, false), false));
        }

        assert_eq!(fields[0].input.text(), "ab");
        assert!(!native.begin_key(&key(ElementState::Pressed, false), false));
    }

    #[test]
    fn native_noop_owns_raw_input_without_replaying_its_default_binding() {
        let mut native = KeyInterpretation::default();
        native.record("noop:");
        assert!(native.begin_key(&key(ElementState::Pressed, false), false));
        assert_eq!(native.pop_command(), None);
    }

    #[test]
    fn ordered_selectors_survive_releases_and_synthetic_focus_keys() {
        let mut native = KeyInterpretation::default();
        let mut unrelated = KeyInterpretation::default();
        native.record("selectAll:");
        native.record("deleteBackward:");
        let pressed = key(ElementState::Pressed, false);
        assert!(!unrelated.begin_key(&pressed, false));
        assert!(!native.begin_key(&key(ElementState::Released, false), false));
        assert!(!native.begin_key(&pressed, true));
        assert!(native.begin_key(&pressed, false));
        assert_eq!(native.pop_command(), Some(EditCommand::SelectAll));
        assert_eq!(
            native.pop_command(),
            Some(EditCommand::Delete(Deletion::Backward))
        );
        assert_eq!(native.pop_command(), None);
    }
}
