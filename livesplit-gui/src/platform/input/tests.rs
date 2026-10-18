//! Window-free coverage of both primary-modifier policies and their public binding.
//!
//! Both backends here are pure flag queries, so the non-native mapping can run on
//! the host without a cross-target build. No native key delivery is certified.

use winit::keyboard::ModifiersState;

use super::{control, macos};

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
