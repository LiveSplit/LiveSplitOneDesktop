//! Keyboard and pointer policy for menus, select-only lists and suggestions.
//!
//! Backends supply immutable platform conventions; controls retain selection,
//! editing, geometry and native lifetime. An editing handoff must close the
//! suggestion popup before the runner redispatches that same key to its owner.

use crate::{
    interaction::events::{ElementState, Key, KeyEvent, MouseButton, NamedKey},
    text::editor::{EditCommand, Movement},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Menu,
    Selection,
    Suggestions,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum KeyAction {
    None,
    Previous,
    Next,
    First,
    Last,
    Left,
    Right,
    Accept,
    Cancel,
    Edit,
    AcceptAndEdit,
}

impl KeyAction {
    fn for_repeat(self, repeat: bool) -> Self {
        // The press that opened a popup may still be held after it appears.
        // Repeats navigate, but never accept the newly exposed default item.
        if repeat && self == Self::Accept {
            Self::None
        } else {
            self
        }
    }
}

/// Only actual platform differences belong here. List navigation and editable
/// combo semantics are shared; widgets must not select a backend themselves.
pub(crate) struct Policy {
    pub space_accepts_menus: bool,
    pub alt_f10_cancels_menus: bool,
    pub context_menu_mouse_state: ElementState,
}

impl Policy {
    pub(crate) fn key_action(&self, kind: Kind, event: &KeyEvent) -> KeyAction {
        if event.state != ElementState::Pressed {
            return KeyAction::None;
        }

        self.pressed_action(kind, event.logical_key.as_ref())
            .for_repeat(event.repeat)
    }

    fn pressed_action(&self, kind: Kind, key: Key<&str>) -> KeyAction {
        // Editable combo boxes retain their text entry semantics while browsing.
        // Space is text, and Tab accepts the active row before normal traversal.
        // https://www.w3.org/WAI/ARIA/apg/patterns/combobox/
        if kind == Kind::Suggestions {
            match key {
                Key::Named(NamedKey::Tab) => return KeyAction::AcceptAndEdit,
                Key::Character(_)
                | Key::Dead(_)
                | Key::Named(
                    NamedKey::Backspace
                    | NamedKey::Delete
                    | NamedKey::ArrowLeft
                    | NamedKey::ArrowRight
                    | NamedKey::Home
                    | NamedKey::End,
                ) => return KeyAction::Edit,
                _ => {}
            }
        }

        if key == Key::Character(" ") {
            return if kind == Kind::Selection || self.space_accepts_menus {
                KeyAction::Accept
            } else {
                KeyAction::None
            };
        }

        match key {
            Key::Named(NamedKey::ArrowUp) => KeyAction::Previous,
            Key::Named(NamedKey::ArrowDown) => KeyAction::Next,
            Key::Named(NamedKey::Home) => KeyAction::First,
            Key::Named(NamedKey::End) => KeyAction::Last,
            Key::Named(NamedKey::ArrowLeft) if kind == Kind::Menu => KeyAction::Left,
            Key::Named(NamedKey::ArrowRight) if kind == Kind::Menu => KeyAction::Right,
            Key::Named(NamedKey::Enter) => KeyAction::Accept,
            Key::Named(NamedKey::Escape) => KeyAction::Cancel,
            Key::Named(NamedKey::Alt | NamedKey::F10)
                if kind == Kind::Menu && self.alt_f10_cancels_menus =>
            {
                KeyAction::Cancel
            }

            _ => KeyAction::None,
        }
    }
}

pub(crate) fn key_action(kind: Kind, event: &KeyEvent) -> KeyAction {
    super::POPUP_POLICY.key_action(kind, event)
}

/// AppKit may translate a remapped key before its raw companion arrives. Lists
/// interpret navigation while leaving field editing with its native owner.
pub(crate) fn edit_action(kind: Kind, command: EditCommand, repeat: bool) -> KeyAction {
    if kind != Kind::Suggestions {
        return KeyAction::None;
    }

    match command {
        EditCommand::Move {
            movement: Movement::Down | Movement::DownOrEnd,
            extend: false,
        } => KeyAction::Next,
        EditCommand::Move {
            movement: Movement::Up | Movement::UpOrStart,
            extend: false,
        } => KeyAction::Previous,
        EditCommand::InsertNewline => KeyAction::Accept,
        EditCommand::NextField { .. } => KeyAction::AcceptAndEdit,
        EditCommand::Cancel => KeyAction::Cancel,
        _ => KeyAction::Edit,
    }
    .for_repeat(repeat)
}

/// Consume a semantic downward movement only for an editable combo's opener.
/// Native backends keep their ordinary Down versus DownOrEnd translation.
pub(crate) fn opens_suggestions(command: EditCommand) -> bool {
    matches!(
        command,
        EditCommand::Move {
            movement: Movement::Down | Movement::DownOrEnd,
            extend: false,
        }
    )
}

/// Menu buttons and select-only combo boxes can open with Return or Space.
/// Editable combo boxes use downward editing intent instead, preserving typing.
pub(crate) fn opens_from_button(event: &KeyEvent) -> bool {
    event.state == ElementState::Pressed
        && !event.repeat
        && matches!(
            event.logical_key.as_ref(),
            Key::Named(NamedKey::Enter) | Key::Character(" ")
        )
}

/// Dedicated menu buttons also open on primary press. A target whose primary
/// gesture has another purpose (such as dragging a header) opts out of that
/// shortcut. Secondary clicks always follow the native press/release policy.
pub(crate) fn opens_context_menu(
    state: ElementState,
    button: MouseButton,
    primary_opens: bool,
) -> bool {
    super::context_menu_mouse_requested(state, button)
        || (primary_opens && button == MouseButton::Left && state == ElementState::Pressed)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PointerAction {
    None,
    Track,
    Accept,
    Cancel,
}

/// One popup's button gesture. Require a press in this popup before accepting
/// its release, so the release which opened a context menu cannot invoke a row
/// newly revealed underneath the pointer. Native grabs and focus stay outside.
#[derive(Default)]
pub(crate) struct Pointer {
    pressed: Option<MouseButton>,
}

impl Pointer {
    pub(crate) fn cancel(&mut self) {
        self.pressed = None;
    }

    pub(crate) fn action(
        &mut self,
        kind: Kind,
        state: ElementState,
        button: MouseButton,
    ) -> PointerAction {
        // Chrome menu commands accept either primary or secondary button on
        // release. A selection list does not interpret secondary clicks as a
        // value choice. macOS Control-click has already been translated by its
        // backend before reaching this shared policy.
        // https://chromium.googlesource.com/chromium/src/+/refs/heads/main/ui/views/controls/menu/menu_model_adapter.cc
        let accepts =
            button == MouseButton::Left || (kind == Kind::Menu && button == MouseButton::Right);

        if !accepts {
            return if state == ElementState::Pressed {
                self.cancel();
                PointerAction::Cancel
            } else {
                PointerAction::None
            };
        }

        match state {
            ElementState::Pressed => {
                self.pressed = Some(button);
                PointerAction::Track
            }
            ElementState::Released if self.pressed == Some(button) => {
                self.pressed = None;
                PointerAction::Accept
            }
            ElementState::Released => PointerAction::None,
        }
    }
}

#[cfg(test)]
mod tests {
    //! Explicit backend tables, independent of native windows and host selection.
    //! Keys describe intent only; widget selection and editing are tested above.

    use crate::{
        interaction::events::{
            ElementState, Key, KeyEvent, KeyLocation, MouseButton, NamedKey, PhysicalKey,
        },
        platform::input::{
            linux, macos,
            popup::{KeyAction, Kind, Pointer, PointerAction, opens_suggestions},
            windows,
        },
        text::editor::{EditCommand, Movement},
    };

    fn key(logical_key: Key) -> KeyEvent {
        KeyEvent {
            physical_key: PhysicalKey::Unidentified,
            key_without_modifiers: logical_key.clone(),
            logical_key,
            text: None,
            location: KeyLocation::Standard,
            state: ElementState::Pressed,
            repeat: false,
            text_with_all_modifiers: None,
        }
    }

    #[test]
    fn held_activation_keys_never_accept_a_new_popup_but_navigation_repeats() {
        for policy in [
            &windows::POPUP_POLICY,
            &linux::POPUP_POLICY,
            &macos::POPUP_POLICY,
        ] {
            for kind in [Kind::Menu, Kind::Selection, Kind::Suggestions] {
                for logical in [Key::Named(NamedKey::Enter), Key::Character(" ".into())] {
                    let mut event = key(logical);
                    let first = policy.key_action(kind, &event);
                    event.repeat = true;

                    assert_eq!(
                        policy.key_action(kind, &event),
                        if first == KeyAction::Accept {
                            KeyAction::None
                        } else {
                            first
                        }
                    );
                }

                let mut down = key(Key::Named(NamedKey::ArrowDown));
                down.repeat = true;
                assert_eq!(policy.key_action(kind, &down), KeyAction::Next);
            }
        }
    }

    #[test]
    fn native_suggestion_commands_preserve_editor_ownership_and_repeat_rules() {
        use crate::platform::input::popup::edit_action;

        for movement in [Movement::Down, Movement::DownOrEnd] {
            assert_eq!(
                edit_action(
                    Kind::Suggestions,
                    EditCommand::Move {
                        movement,
                        extend: false
                    },
                    true
                ),
                KeyAction::Next
            );
        }

        assert_eq!(
            edit_action(Kind::Suggestions, EditCommand::InsertNewline, false),
            KeyAction::Accept
        );

        assert_eq!(
            edit_action(Kind::Suggestions, EditCommand::InsertNewline, true),
            KeyAction::None
        );

        assert_eq!(
            edit_action(Kind::Suggestions, EditCommand::Copy, false),
            KeyAction::Edit
        );

        assert_eq!(
            edit_action(
                Kind::Suggestions,
                EditCommand::NextField { backwards: false },
                false
            ),
            KeyAction::AcceptAndEdit
        );

        assert_eq!(
            edit_action(Kind::Menu, EditCommand::InsertNewline, false),
            KeyAction::None
        );
    }

    #[test]
    fn editable_suggestions_keep_typing_separate_from_selection_on_every_backend() {
        for policy in [
            &windows::POPUP_POLICY,
            &linux::POPUP_POLICY,
            &macos::POPUP_POLICY,
        ] {
            for (named, expected) in [
                (NamedKey::ArrowDown, KeyAction::Next),
                (NamedKey::ArrowUp, KeyAction::Previous),
                (NamedKey::Enter, KeyAction::Accept),
                (NamedKey::Escape, KeyAction::Cancel),
                (NamedKey::Backspace, KeyAction::Edit),
                (NamedKey::ArrowLeft, KeyAction::Edit),
                (NamedKey::Home, KeyAction::Edit),
                (NamedKey::End, KeyAction::Edit),
                (NamedKey::Tab, KeyAction::AcceptAndEdit),
            ] {
                let mut event = key(Key::Named(named));
                assert_eq!(policy.key_action(Kind::Suggestions, &event), expected);
                event.state = ElementState::Released;

                assert_eq!(
                    policy.key_action(Kind::Suggestions, &event),
                    KeyAction::None
                );
            }

            let mut event = key(Key::Character(" ".into()));

            for text in [" ", "Z", "é", "👩‍💻"] {
                event.logical_key = Key::Character(text.into());

                assert_eq!(
                    policy.key_action(Kind::Suggestions, &event),
                    KeyAction::Edit
                );
            }
        }
    }

    #[test]
    fn menu_space_and_cancellation_follow_the_backend_instead_of_the_widget() {
        for (policy, space, alt) in [
            (&windows::POPUP_POLICY, KeyAction::None, KeyAction::Cancel),
            (&linux::POPUP_POLICY, KeyAction::None, KeyAction::None),
            (&macos::POPUP_POLICY, KeyAction::Accept, KeyAction::None),
        ] {
            assert_eq!(
                policy.key_action(Kind::Menu, &key(Key::Character(" ".into()))),
                space
            );

            assert_eq!(
                policy.key_action(Kind::Menu, &key(Key::Named(NamedKey::Alt))),
                alt
            );

            assert_eq!(
                policy.key_action(Kind::Menu, &key(Key::Named(NamedKey::F10))),
                alt
            );

            assert_eq!(
                policy.key_action(Kind::Menu, &key(Key::Named(NamedKey::Enter))),
                KeyAction::Accept
            );

            assert_eq!(
                policy.key_action(Kind::Selection, &key(Key::Character(" ".into()))),
                KeyAction::Accept
            );
        }
    }

    #[test]
    fn context_menu_opening_uses_the_native_button_transition() {
        assert_eq!(
            windows::POPUP_POLICY.context_menu_mouse_state,
            ElementState::Released
        );

        assert_eq!(
            linux::POPUP_POLICY.context_menu_mouse_state,
            ElementState::Pressed
        );

        assert_eq!(
            macos::POPUP_POLICY.context_menu_mouse_state,
            ElementState::Pressed
        );

        for state in [ElementState::Pressed, ElementState::Released] {
            assert!(!crate::platform::input::context_menu_mouse_requested(
                state,
                MouseButton::Left
            ));
            assert!(!crate::platform::input::context_menu_mouse_requested(
                state,
                MouseButton::Middle
            ));
        }
    }

    #[test]
    fn downward_edit_intents_open_suggestions_without_hijacking_selection_or_end_keys() {
        for movement in [Movement::Down, Movement::DownOrEnd] {
            assert!(opens_suggestions(EditCommand::Move {
                movement,
                extend: false
            }));
            assert!(!opens_suggestions(EditCommand::Move {
                movement,
                extend: true
            }));
        }

        for movement in [
            Movement::Right,
            Movement::WordRight,
            Movement::LineEnd,
            Movement::ParagraphForward,
            Movement::DocumentEnd,
        ] {
            assert!(!opens_suggestions(EditCommand::Move {
                movement,
                extend: false
            }));
        }
    }

    #[test]
    fn popup_pointer_requires_a_matching_press_and_accepts_menu_secondary_clicks_on_release() {
        for kind in [Kind::Menu, Kind::Selection, Kind::Suggestions] {
            let mut pointer = Pointer::default();

            assert_eq!(
                pointer.action(kind, ElementState::Released, MouseButton::Left),
                PointerAction::None
            );

            assert_eq!(
                pointer.action(kind, ElementState::Pressed, MouseButton::Left),
                PointerAction::Track
            );

            assert_eq!(
                pointer.action(kind, ElementState::Released, MouseButton::Right),
                PointerAction::None
            );

            assert_eq!(
                pointer.action(kind, ElementState::Released, MouseButton::Left),
                PointerAction::Accept
            );

            let expected = if kind == Kind::Menu {
                PointerAction::Track
            } else {
                PointerAction::Cancel
            };

            assert_eq!(
                pointer.action(kind, ElementState::Pressed, MouseButton::Right),
                expected
            );

            let expected = if kind == Kind::Menu {
                PointerAction::Accept
            } else {
                PointerAction::None
            };

            assert_eq!(
                pointer.action(kind, ElementState::Released, MouseButton::Right),
                expected
            );

            pointer.action(kind, ElementState::Pressed, MouseButton::Left);
            pointer.cancel();

            assert_eq!(
                pointer.action(kind, ElementState::Released, MouseButton::Left),
                PointerAction::None
            );
        }
    }
}
