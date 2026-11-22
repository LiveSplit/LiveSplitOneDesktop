//! Window-free coverage of native modifier, pointer and key-binding policies.
//!
//! Backend policies and gesture pairing run on the host without cross-target
//! builds. These tests certify no native mouse or keyboard event delivery.

use crate::{
    interaction::{
        bindings::{self, DialogKeyAction, control, linux, windows},
        events::{
            ElementState, Key, KeyEvent, KeyLocation, ModifiersState, MouseButton, NamedKey,
            PhysicalKey,
        },
    },
    platform::input,
    text::{
        editing::bindings::{self as edit_bindings, common as editing},
        editor::{EditCommand, Movement},
    },
};
#[test]
fn macos_control_click_uses_the_secondary_button_and_preserves_other_buttons() {
    for bits in 0..16 {
        let modifiers = [
            ModifiersState::SHIFT,
            ModifiersState::CONTROL,
            ModifiersState::ALT,
            ModifiersState::META,
        ]
        .into_iter()
        .enumerate()
        .filter(|(index, _)| bits & (1 << index) != 0)
        .fold(ModifiersState::empty(), |flags, (_, flag)| flags | flag);

        for button in [
            MouseButton::Left,
            MouseButton::Right,
            MouseButton::Middle,
            MouseButton::Back,
            MouseButton::Forward,
            MouseButton::Other(12),
        ] {
            let expected = if button == MouseButton::Left && modifiers.control_key() {
                MouseButton::Right
            } else {
                button
            };
            let mut pointer = crate::platform::input::macos::PointerButtons::default();

            assert_eq!(
                pointer.translate(ElementState::Pressed, button, modifiers),
                expected,
            );

            assert_eq!(
                pointer.translate(ElementState::Released, button, ModifiersState::empty()),
                expected,
            );
        }
    }
}

#[test]
fn changing_control_during_a_click_cannot_change_its_release_or_the_next_click() {
    let mut pointer = crate::platform::input::macos::PointerButtons::default();

    for (pressed, released, expected) in [
        (
            ModifiersState::CONTROL,
            ModifiersState::empty(),
            MouseButton::Right,
        ),
        (
            ModifiersState::empty(),
            ModifiersState::CONTROL,
            MouseButton::Left,
        ),
        (
            ModifiersState::empty(),
            ModifiersState::empty(),
            MouseButton::Left,
        ),
    ] {
        assert_eq!(
            pointer.translate(ElementState::Pressed, MouseButton::Left, pressed),
            expected,
        );

        assert_eq!(
            pointer.translate(ElementState::Released, MouseButton::Left, released),
            expected,
        );
    }
}

#[test]
fn popup_handoffs_and_other_buttons_do_not_replace_the_owners_control_click() {
    let mut owner = crate::platform::input::macos::PointerButtons::default();
    let mut popup = crate::platform::input::macos::PointerButtons::default();

    assert_eq!(
        owner.translate(
            ElementState::Pressed,
            MouseButton::Left,
            ModifiersState::CONTROL
        ),
        MouseButton::Right,
    );

    // A menu may take focus before the owner's release. Its own ordinary clicks
    // and simultaneous physical buttons must not overwrite that owner's pair.
    for state in [ElementState::Pressed, ElementState::Released] {
        assert_eq!(
            popup.translate(state, MouseButton::Left, ModifiersState::empty()),
            MouseButton::Left,
        );

        assert_eq!(
            owner.translate(state, MouseButton::Middle, ModifiersState::CONTROL),
            MouseButton::Middle,
        );
    }

    assert_eq!(
        owner.translate(
            ElementState::Released,
            MouseButton::Left,
            ModifiersState::empty()
        ),
        MouseButton::Right,
    );
}

#[test]
fn fresh_primary_presses_replace_lost_releases_without_reusing_a_control_click() {
    let mut pointer = crate::platform::input::macos::PointerButtons::default();

    pointer.translate(
        ElementState::Pressed,
        MouseButton::Left,
        ModifiersState::CONTROL,
    );

    for state in [ElementState::Pressed, ElementState::Released] {
        assert_eq!(
            pointer.translate(state, MouseButton::Left, ModifiersState::empty()),
            MouseButton::Left,
        );
    }

    // An unmatched up is not a new Control-click: context-menu intent is chosen
    // only by a press, so releasing over a new window cannot open another menu.
    assert_eq!(
        pointer.translate(
            ElementState::Released,
            MouseButton::Left,
            ModifiersState::CONTROL
        ),
        MouseButton::Left,
    );
}

#[test]
fn native_pointer_binding_reserves_control_click_only_on_macos() {
    for modifiers in [
        ModifiersState::empty(),
        ModifiersState::CONTROL,
        ModifiersState::META,
        ModifiersState::CONTROL | ModifiersState::SHIFT,
    ] {
        for button in [MouseButton::Left, MouseButton::Right, MouseButton::Middle] {
            let mut pointer = input::PointerButtons::default();
            let expected = if cfg!(target_os = "macos")
                && modifiers.control_key()
                && button == MouseButton::Left
            {
                MouseButton::Right
            } else {
                button
            };

            for state in [ElementState::Pressed, ElementState::Released] {
                assert_eq!(pointer.translate(state, button, modifiers), expected);
            }
        }
    }
}

#[test]
fn dialog_return_targets_are_independent_of_space_and_button_focus() {
    for footer_has_focus in [false, true] {
        for (key, conventional, apple) in [
            (
                Key::Named(NamedKey::Enter),
                if footer_has_focus {
                    DialogKeyAction::Widget
                } else {
                    DialogKeyAction::Default
                },
                DialogKeyAction::Default,
            ),
            (
                Key::Named(NamedKey::Escape),
                DialogKeyAction::Cancel,
                DialogKeyAction::Cancel,
            ),
            (
                Key::Character(" "),
                DialogKeyAction::Widget,
                DialogKeyAction::Widget,
            ),
            (
                Key::Character("."),
                DialogKeyAction::Widget,
                DialogKeyAction::Widget,
            ),
            (
                Key::Named(NamedKey::Tab),
                DialogKeyAction::Widget,
                DialogKeyAction::Widget,
            ),
        ] {
            assert_eq!(
                control::dialog_key_action(key.clone(), ModifiersState::empty(), footer_has_focus),
                conventional
            );

            assert_eq!(
                bindings::macos::dialog_key_action(
                    key.clone(),
                    ModifiersState::empty(),
                    footer_has_focus
                ),
                apple
            );

            let expected = if cfg!(target_os = "macos") {
                apple
            } else {
                conventional
            };

            assert_eq!(
                bindings::dialog_key_action(key, ModifiersState::empty(), footer_has_focus),
                expected
            );
        }
    }
}

#[test]
fn dialog_cancel_chords_require_exact_native_modifiers() {
    for bits in 0..16 {
        let modifiers = [
            ModifiersState::SHIFT,
            ModifiersState::CONTROL,
            ModifiersState::ALT,
            ModifiersState::META,
        ]
        .into_iter()
        .enumerate()
        .filter(|(index, _)| bits & (1 << index) != 0)
        .fold(ModifiersState::empty(), |flags, (_, flag)| flags | flag);
        let cancel = modifiers == ModifiersState::META;

        assert_eq!(
            bindings::macos::dialog_key_action(Key::Character("."), modifiers, false),
            if cancel {
                DialogKeyAction::Cancel
            } else {
                DialogKeyAction::Widget
            }
        );

        assert_eq!(
            edit_bindings::macos::edit_shortcut(Key::Character("."), modifiers),
            cancel.then_some(EditCommand::Cancel)
        );

        assert_eq!(
            control::dialog_key_action(Key::Character("."), modifiers, false),
            DialogKeyAction::Widget
        );

        for key in [Key::Named(NamedKey::Enter), Key::Named(NamedKey::Escape)] {
            if !modifiers.is_empty() {
                assert_eq!(
                    bindings::macos::dialog_key_action(key.clone(), modifiers, true),
                    DialogKeyAction::Ignore
                );
            }

            let expected = if key == Key::Named(NamedKey::Escape) {
                DialogKeyAction::Cancel
            } else {
                DialogKeyAction::Widget
            };
            assert_eq!(control::dialog_key_action(key, modifiers, true), expected);
        }

        // Modified Space can carry layout text, notably Option-space. Keep it
        // with the widget instead of treating every modifier as a shortcut.
        for footer_has_focus in [false, true] {
            assert_eq!(
                bindings::macos::dialog_key_action(
                    Key::Character(" "),
                    modifiers,
                    footer_has_focus
                ),
                DialogKeyAction::Widget,
            );
        }
    }
}

#[test]
fn backspace_and_delete_match_their_modifiers_exactly() {
    use crate::text::editor::{Boundary, Deletion};

    const NONE: ModifiersState = ModifiersState::empty();
    const CTRL: ModifiersState = ModifiersState::CONTROL;
    const SHIFT: ModifiersState = ModifiersState::SHIFT;
    const ALT: ModifiersState = ModifiersState::ALT;
    const META: ModifiersState = ModifiersState::META;
    let delete = |deletion| Some(EditCommand::Delete(deletion));

    // (key, modifiers, Windows, Linux), after Chromium's key table.
    for (key, modifiers, on_windows, on_linux) in [
        (
            NamedKey::Backspace,
            NONE,
            delete(Deletion::Backward),
            delete(Deletion::Backward),
        ),
        (
            NamedKey::Backspace,
            SHIFT,
            delete(Deletion::Backward),
            delete(Deletion::Backward),
        ),
        (
            NamedKey::Backspace,
            CTRL,
            delete(Deletion::WordBackward),
            delete(Deletion::WordBackward),
        ),
        (
            NamedKey::Backspace,
            CTRL | SHIFT,
            None,
            Some(EditCommand::Kill(Boundary::LineStart)),
        ),
        (NamedKey::Backspace, ALT, Some(EditCommand::Undo), None),
        (
            NamedKey::Backspace,
            ALT | SHIFT,
            Some(EditCommand::Redo),
            None,
        ),
        // AltGr: Control+Alt as Windows reports it, or as the Win32 backend
        // reports it; neither deletes.
        (NamedKey::Backspace, CTRL | ALT, None, None),
        (NamedKey::Backspace, ModifiersState::ALT_GRAPH, None, None),
        (NamedKey::Delete, ModifiersState::ALT_GRAPH, None, None),
        (NamedKey::Backspace, META, None, None),
        (
            NamedKey::Delete,
            NONE,
            delete(Deletion::Forward),
            delete(Deletion::Forward),
        ),
        (
            NamedKey::Delete,
            CTRL,
            delete(Deletion::WordForward),
            delete(Deletion::WordForward),
        ),
        (
            NamedKey::Delete,
            SHIFT,
            Some(EditCommand::Cut),
            Some(EditCommand::Cut),
        ),
        (NamedKey::Delete, CTRL | SHIFT, None, None),
        (NamedKey::Delete, ALT, None, None),
    ] {
        assert_eq!(
            editing::named(key, modifiers, edit_bindings::windows::EDITING_POLICY),
            on_windows,
            "{key:?} with {modifiers:?} on Windows"
        );
        assert_eq!(
            editing::named(key, modifiers, edit_bindings::linux::EDITING_POLICY),
            on_linux,
            "{key:?} with {modifiers:?} on Linux"
        );
    }
}

#[test]
fn navigation_keys_match_chromiums_bindings_exactly() {
    use ModifiersState as M;

    // Chromium's Windows and Linux table: plain and with Control, each also
    // with Shift to extend. Page keys have no Control binding.
    for (key, plain, control) in [
        (
            NamedKey::ArrowLeft,
            Some(Movement::Left),
            Some(Movement::WordLeft),
        ),
        (
            NamedKey::ArrowRight,
            Some(Movement::Right),
            Some(Movement::WordRight),
        ),
        (
            NamedKey::ArrowUp,
            Some(Movement::Up),
            Some(Movement::ParagraphUp),
        ),
        (
            NamedKey::ArrowDown,
            Some(Movement::Down),
            Some(Movement::ParagraphDown),
        ),
        (
            NamedKey::Home,
            Some(Movement::LineStart),
            Some(Movement::DocumentStart),
        ),
        (
            NamedKey::End,
            Some(Movement::LineEnd),
            Some(Movement::DocumentEnd),
        ),
        (NamedKey::PageUp, Some(Movement::PageUp), None),
        (NamedKey::PageDown, Some(Movement::PageDown), None),
    ] {
        for policy in [
            edit_bindings::windows::EDITING_POLICY,
            edit_bindings::linux::EDITING_POLICY,
        ] {
            for extend in [false, true] {
                let shift = if extend { M::SHIFT } else { M::empty() };
                let command = |movement: Option<Movement>| {
                    movement.map(|movement| EditCommand::Move { movement, extend })
                };
                assert_eq!(
                    editing::named(key, shift, policy),
                    command(plain),
                    "{key:?}"
                );
                assert_eq!(
                    editing::named(key, M::CONTROL | shift, policy),
                    command(control),
                    "Control+{key:?}"
                );

                // Any other modifier leaves the chord unbound, rather than
                // falling back to a looser binding.
                for extra in [M::ALT, M::META, M::ALT_GRAPH, M::CONTROL | M::ALT] {
                    assert_eq!(
                        editing::named(key, extra | shift, policy),
                        None,
                        "{key:?} with {:?}",
                        extra | shift
                    );
                }
            }
        }
    }

    // Every forward movement key can accept an inline completion: Right,
    // End and Ctrl+Right/End/Down, as before Ctrl+Down moved by paragraph.
    for policy in [
        edit_bindings::windows::EDITING_POLICY,
        edit_bindings::linux::EDITING_POLICY,
    ] {
        for (key, modifiers) in [
            (NamedKey::ArrowRight, M::empty()),
            (NamedKey::End, M::empty()),
            (NamedKey::ArrowRight, M::CONTROL),
            (NamedKey::End, M::CONTROL),
            (NamedKey::ArrowDown, M::CONTROL),
        ] {
            let command = editing::named(key, modifiers, policy).expect("a bound chord");
            assert!(
                crate::text::editor::native::completion_movement(command).is_some(),
                "{modifiers:?}+{key:?}"
            );
        }
    }

    assert_eq!(
        edit_bindings::control::edit_shortcut(Key::Character("y"), ModifiersState::CONTROL),
        Some(EditCommand::Redo)
    );

    assert_eq!(
        edit_bindings::control::edit_shortcut(Key::Character("y"), ModifiersState::empty()),
        None
    );
}

#[test]
fn context_menu_bindings_are_platform_owned_and_require_exact_modifiers() {
    // AltGr, which the Win32 backend reports instead of Control and Alt,
    // counts as a modifier too: AltGr+Menu and AltGr+Shift+F10 open nothing.
    for bits in 0..32 {
        let modifiers = [
            ModifiersState::SHIFT,
            ModifiersState::CONTROL,
            ModifiersState::ALT,
            ModifiersState::META,
            ModifiersState::ALT_GRAPH,
        ]
        .into_iter()
        .enumerate()
        .filter(|(index, _)| bits & (1 << index) != 0)
        .fold(ModifiersState::empty(), |flags, (_, flag)| flags | flag);

        for named in [NamedKey::ContextMenu, NamedKey::F10, NamedKey::Enter] {
            let key = Key::Named(named);
            let menu = named == NamedKey::ContextMenu && modifiers.is_empty();

            assert_eq!(
                control::context_menu_shortcut(key.as_ref(), modifiers),
                menu || named == NamedKey::F10 && modifiers == ModifiersState::SHIFT
            );

            assert_eq!(
                bindings::macos::context_menu_shortcut(key.as_ref(), modifiers),
                menu
            );
        }
    }
}

#[test]
fn context_menu_requests_use_each_platforms_transition_without_auto_repeat() {
    let mut event = KeyEvent {
        physical_key: PhysicalKey::Unidentified,
        logical_key: Key::Named(NamedKey::ContextMenu),
        key_without_modifiers: Key::Named(NamedKey::ContextMenu),
        text: None,
        text_with_all_modifiers: None,
        location: KeyLocation::Standard,
        state: ElementState::Pressed,
        repeat: false,
    };

    for named in [NamedKey::ContextMenu, NamedKey::F10] {
        event.logical_key = Key::Named(named);
        let modifiers = if named == NamedKey::F10 {
            ModifiersState::SHIFT
        } else {
            ModifiersState::empty()
        };

        for state in [ElementState::Pressed, ElementState::Released] {
            event.state = state;

            for repeat in [false, true] {
                event.repeat = repeat;
                let windows = !repeat
                    && state
                        == if named == NamedKey::ContextMenu {
                            ElementState::Released
                        } else {
                            ElementState::Pressed
                        };

                let linux = !repeat && state == ElementState::Pressed;
                let macos = linux && named == NamedKey::ContextMenu;
                assert_eq!(windows::context_menu_requested(&event, modifiers), windows);
                assert_eq!(linux::context_menu_requested(&event, modifiers), linux);
                assert_eq!(
                    bindings::macos::context_menu_requested(&event, modifiers),
                    macos
                );
                let selected = if cfg!(target_os = "windows") {
                    windows
                } else if cfg!(target_os = "macos") {
                    macos
                } else {
                    linux
                };

                assert_eq!(
                    bindings::context_menu_requested(&event, modifiers),
                    selected
                );

                // With AltGr held as well, no transition requests a menu.
                let alt_graph = modifiers | ModifiersState::ALT_GRAPH;
                assert!(!windows::context_menu_requested(&event, alt_graph));
                assert!(!linux::context_menu_requested(&event, alt_graph));
                assert!(!bindings::macos::context_menu_requested(&event, alt_graph));
            }
        }
    }
}

#[test]
fn primary_modifier_mapping_preserves_all_flag_combinations() {
    for control_active in [false, true] {
        for meta_active in [false, true] {
            for extras in [
                ModifiersState::empty(),
                ModifiersState::SHIFT,
                ModifiersState::ALT,
                ModifiersState::SHIFT | ModifiersState::ALT,
            ] {
                let mut modifiers = extras;

                if control_active {
                    modifiers.insert(ModifiersState::CONTROL);
                }

                if meta_active {
                    modifiers.insert(ModifiersState::META);
                }

                assert_eq!(control::command_modifier_active(modifiers), control_active);
                assert_eq!(
                    bindings::macos::command_modifier_active(modifiers),
                    meta_active
                );
                let expected = if cfg!(target_os = "macos") {
                    meta_active
                } else {
                    control_active
                };

                assert_eq!(crate::command_modifier_active(modifiers), expected);
            }
        }
    }
}

#[test]
fn control_backends_page_the_caret_by_seven_eighths_of_the_viewport() {
    // Chromium's page step on Windows and Linux keeps an eighth of the last
    // page visible.
    for (height, page) in [(0.0, 0.0), (8.0, 7.0), (160.0, 140.0), (360.0, 315.0)] {
        assert_eq!(edit_bindings::control::caret_page_distance(height), page);
    }
}

#[test]
fn secondary_click_opening_matches_each_platform_transition() {
    assert_eq!(
        windows::POPUP_POLICY.context_menu_mouse_state,
        ElementState::Released
    );

    assert_eq!(
        linux::POPUP_POLICY.context_menu_mouse_state,
        ElementState::Pressed
    );

    assert_eq!(
        bindings::macos::POPUP_POLICY.context_menu_mouse_state,
        ElementState::Pressed
    );

    for state in [ElementState::Pressed, ElementState::Released] {
        for button in [MouseButton::Left, MouseButton::Middle, MouseButton::Right] {
            assert_eq!(
                bindings::context_menu_mouse_requested(state, button),
                button == MouseButton::Right
                    && state == bindings::POPUP_POLICY.context_menu_mouse_state
            );
        }
    }
}

#[test]
fn documents_scroll_with_plain_page_keys_where_fields_move_the_caret() {
    use crate::text::editor::ScrollTarget;

    let mut event = KeyEvent {
        physical_key: PhysicalKey::Unidentified,
        logical_key: Key::Named(NamedKey::Home),
        key_without_modifiers: Key::Named(NamedKey::Home),
        text: None,
        text_with_all_modifiers: None,
        location: KeyLocation::Standard,
        state: ElementState::Pressed,
        repeat: false,
    };

    for (key, movement) in [
        (NamedKey::Home, Movement::DocumentStart),
        (NamedKey::End, Movement::DocumentEnd),
    ] {
        event.logical_key = Key::Named(key);

        for extend in [false, true] {
            let modifiers = ModifiersState::CONTROL
                | if extend {
                    ModifiersState::SHIFT
                } else {
                    ModifiersState::empty()
                };

            assert_eq!(
                edit_bindings::control::document_command_for_key(&event, modifiers),
                Some(EditCommand::Move { movement, extend })
            );

            // Fields move to their own ends with the same keys.
            assert_eq!(
                editing::named(key, modifiers, edit_bindings::windows::EDITING_POLICY),
                Some(EditCommand::Move { movement, extend })
            );
        }
    }

    for (key, movement, scroll) in [
        (NamedKey::PageUp, Movement::PageUp, ScrollTarget::PageUp),
        (
            NamedKey::PageDown,
            Movement::PageDown,
            ScrollTarget::PageDown,
        ),
    ] {
        event.logical_key = Key::Named(key);

        assert_eq!(
            edit_bindings::control::document_command_for_key(&event, ModifiersState::empty()),
            Some(EditCommand::Scroll(scroll))
        );

        // A focused field moves its caret by a page instead.
        assert_eq!(
            editing::named(
                key,
                ModifiersState::empty(),
                edit_bindings::windows::EDITING_POLICY
            ),
            Some(EditCommand::Move {
                movement,
                extend: false
            })
        );

        assert_eq!(
            edit_bindings::control::document_command_for_key(&event, ModifiersState::SHIFT),
            Some(EditCommand::Move {
                movement,
                extend: true
            })
        );

        event.state = ElementState::Released;

        assert_eq!(
            edit_bindings::control::document_command_for_key(&event, ModifiersState::SHIFT),
            None
        );

        event.state = ElementState::Pressed;
    }
}
