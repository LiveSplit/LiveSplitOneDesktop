//! Window-free coverage of both primary-modifier policies and their public binding.
//!
//! Both backends here are pure flag queries, so the non-native mapping can run on
//! the host without a cross-target build. No native key delivery is certified.

use crate::{
    platform::input::{self, control, editing, linux, macos, windows},
    text_input::{EditCommand, Movement},
};
use winit::keyboard::{Key, ModifiersState, NamedKey};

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
        editing::shortcut(Key::Character("y"), ModifiersState::CONTROL, true),
        Some(EditCommand::Redo)
    );
    assert_eq!(
        editing::shortcut(Key::Character("y"), ModifiersState::empty(), false),
        None
    );
}

#[test]
fn context_menu_bindings_are_platform_owned_and_require_exact_modifiers() {
    use winit::keyboard::{Key, NamedKey};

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
    use winit::{
        event::{ElementState, KeyEvent},
        keyboard::{Key, KeyLocation, NamedKey, NativeKeyCode, PhysicalKey},
    };

    let mut event = KeyEvent {
        physical_key: PhysicalKey::Unidentified(NativeKeyCode::Unidentified),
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
