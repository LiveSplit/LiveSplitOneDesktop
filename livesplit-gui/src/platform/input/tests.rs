//! Window-free coverage of native modifier, pointer and key-binding policies.
//!
//! Backend policies and gesture pairing run on the host without cross-target
//! builds. These tests certify no native mouse or keyboard event delivery.

use crate::{
    input::{
        ElementState, Key, KeyEvent, KeyLocation, ModifiersState, MouseButton, NamedKey,
        PhysicalKey,
    },
    platform::input::{self, DialogKeyAction, control, editing, linux, macos, windows},
    text_input::{EditCommand, Movement},
};
// The focus-return case observes the portable engine's keyboard editing, which
// receives the admitted key after the winit backend translates it.
#[cfg(not(native_text))]
use crate::{
    platform::winit::input as winit_input,
    text_input::{TextInputField, controller_without_clipboard},
};
// Admission filters winit's own events before they are translated, so those
// cases build winit's types; the aliases keep them apart from the GUI's.
use winit::{
    event::{self as winit_event, WindowEvent},
    keyboard as winit_keyboard,
};

fn character_event(
    text: &str,
    state: winit_event::ElementState,
    repeat: bool,
    synthetic: bool,
) -> WindowEvent {
    let logical_key = winit_keyboard::Key::Character(text.into());
    let text = (state == winit_event::ElementState::Pressed).then(|| text.into());

    WindowEvent::KeyboardInput {
        device_id: None,
        event: winit_event::KeyEvent {
            physical_key: winit_keyboard::PhysicalKey::Unidentified(
                winit_keyboard::NativeKeyCode::Unidentified,
            ),
            key_without_modifiers: logical_key.clone(),
            logical_key,
            text: text.clone(),
            text_with_all_modifiers: text,
            location: KeyLocation::Standard,
            state,
            repeat,
        },
        is_synthetic: synthetic,
    }
}

#[cfg(not(native_text))]
#[test]
fn popup_focus_return_inserts_each_character_once_and_preserves_real_repeats() {
    for text in ["t", "r", " ", "é", "👩‍💻"] {
        let mut controller = controller_without_clipboard();
        let mut fields = [TextInputField::new((), "query".into(), false)];
        fields[0].input.set_caret("query".len(), false);

        // The real press is returned by the popup. Windows/X11 can then report
        // release/press reconciliation while focus moves back to the owner,
        // before the user's actual repeat or release arrives.
        for event in [
            character_event(text, winit_event::ElementState::Pressed, false, false),
            character_event(text, winit_event::ElementState::Released, false, true),
            character_event(text, winit_event::ElementState::Pressed, false, true),
            character_event(text, winit_event::ElementState::Pressed, true, false),
            character_event(text, winit_event::ElementState::Released, false, false),
        ] {
            if let Some(WindowEvent::KeyboardInput { event, .. }) = input::for_dispatch(event) {
                let event = winit_input::key_event(&event);
                controller.handle_keyboard_input(&mut fields, &[], &event);
            }
        }

        assert_eq!(fields[0].input.text(), format!("query{text}{text}"));
    }
}

#[test]
fn focus_keys_never_reach_popup_navigation_or_shortcuts_but_native_events_survive() {
    for key in [
        NamedKey::ArrowDown,
        NamedKey::Enter,
        NamedKey::Tab,
        NamedKey::Backspace,
    ] {
        for state in [
            winit_event::ElementState::Pressed,
            winit_event::ElementState::Released,
        ] {
            let mut native = character_event("", state, false, false);

            if let WindowEvent::KeyboardInput { event, .. } = &mut native {
                event.logical_key = winit_keyboard::Key::Named(key);
                event.key_without_modifiers = winit_keyboard::Key::Named(key);
                event.text = None;
                event.text_with_all_modifiers = None;
            }

            let mut synthetic = native.clone();

            if let WindowEvent::KeyboardInput { is_synthetic, .. } = &mut synthetic {
                *is_synthetic = true;
            }

            assert!(input::for_dispatch(synthetic).is_none());
            assert_eq!(input::for_dispatch(native.clone()), Some(native));
        }
    }

    // Focus notifications, modifier changes and IME text have their own
    // semantics; admission must preserve those instead of filtering by timing.
    for event in [
        WindowEvent::Focused(false),
        WindowEvent::Focused(true),
        WindowEvent::ModifiersChanged(winit_keyboard::ModifiersState::CONTROL.into()),
        WindowEvent::Ime(winit_event::Ime::Commit("文字".into())),
    ] {
        assert_eq!(input::for_dispatch(event.clone()), Some(event));
    }
}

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
            let mut pointer = macos::PointerButtons::default();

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
    let mut pointer = macos::PointerButtons::default();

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
    let mut owner = macos::PointerButtons::default();
    let mut popup = macos::PointerButtons::default();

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
    let mut pointer = macos::PointerButtons::default();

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
                macos::dialog_key_action(key.clone(), ModifiersState::empty(), footer_has_focus),
                apple
            );

            let expected = if cfg!(target_os = "macos") {
                apple
            } else {
                conventional
            };

            assert_eq!(
                input::dialog_key_action(key, ModifiersState::empty(), footer_has_focus),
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
            macos::dialog_key_action(Key::Character("."), modifiers, false),
            if cancel {
                DialogKeyAction::Cancel
            } else {
                DialogKeyAction::Widget
            }
        );

        assert_eq!(
            macos::edit_shortcut(Key::Character("."), modifiers),
            cancel.then_some(EditCommand::Cancel)
        );

        assert_eq!(
            control::dialog_key_action(Key::Character("."), modifiers, false),
            DialogKeyAction::Widget
        );

        for key in [Key::Named(NamedKey::Enter), Key::Named(NamedKey::Escape)] {
            if !modifiers.is_empty() {
                assert_eq!(
                    macos::dialog_key_action(key.clone(), modifiers, true),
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
                macos::dialog_key_action(Key::Character(" "), modifiers, footer_has_focus),
                DialogKeyAction::Widget,
            );
        }
    }
}

#[test]
fn shared_editing_policy_keeps_control_word_movement_and_existing_redo() {
    assert_eq!(
        editing::named(NamedKey::ArrowLeft, ModifiersState::CONTROL),
        Some(EditCommand::Move {
            movement: Movement::WordLeft,
            extend: false
        })
    );

    assert_eq!(
        editing::named(NamedKey::Home, ModifiersState::CONTROL),
        Some(EditCommand::Move {
            movement: Movement::LineStart,
            extend: false
        })
    );

    assert_eq!(
        control::edit_shortcut(Key::Character("y"), ModifiersState::CONTROL),
        Some(EditCommand::Redo)
    );

    assert_eq!(
        control::edit_shortcut(Key::Character("y"), ModifiersState::empty()),
        None
    );
}

#[test]
fn context_menu_bindings_are_platform_owned_and_require_exact_modifiers() {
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

        for named in [NamedKey::ContextMenu, NamedKey::F10, NamedKey::Enter] {
            let key = Key::Named(named);
            let menu = named == NamedKey::ContextMenu && modifiers.is_empty();

            assert_eq!(
                control::context_menu_shortcut(key.as_ref(), modifiers),
                menu || named == NamedKey::F10 && modifiers == ModifiersState::SHIFT
            );

            assert_eq!(macos::context_menu_shortcut(key.as_ref(), modifiers), menu);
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
                assert_eq!(macos::context_menu_requested(&event, modifiers), macos);
                let selected = if cfg!(target_os = "windows") {
                    windows
                } else if cfg!(target_os = "macos") {
                    macos
                } else {
                    linux
                };

                assert_eq!(input::context_menu_requested(&event, modifiers), selected);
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
                assert_eq!(macos::command_modifier_active(modifiers), meta_active);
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
fn control_backends_page_the_caret_by_the_whole_viewport() {
    for height in [0.0, 5.0, 180.0, 360.0] {
        assert_eq!(control::caret_page_distance(height), height);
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
        macos::POPUP_POLICY.context_menu_mouse_state,
        ElementState::Pressed
    );

    for state in [ElementState::Pressed, ElementState::Released] {
        for button in [MouseButton::Left, MouseButton::Middle, MouseButton::Right] {
            assert_eq!(
                input::context_menu_mouse_requested(state, button),
                button == MouseButton::Right
                    && state == input::POPUP_POLICY.context_menu_mouse_state
            );
        }
    }
}

#[test]
fn document_bindings_extend_windows_linux_navigation_without_changing_text_fields() {
    use crate::text_input::ScrollTarget;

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
                control::document_command_for_key(&event, modifiers),
                Some(EditCommand::Move { movement, extend })
            );

            assert_ne!(
                editing::named(key, modifiers),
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
            control::document_command_for_key(&event, ModifiersState::empty()),
            Some(EditCommand::Scroll(scroll))
        );

        assert_eq!(
            control::document_command_for_key(&event, ModifiersState::SHIFT),
            Some(EditCommand::Move {
                movement,
                extend: true
            })
        );

        event.state = ElementState::Released;

        assert_eq!(
            control::document_command_for_key(&event, ModifiersState::SHIFT),
            None
        );

        event.state = ElementState::Pressed;
    }
}
