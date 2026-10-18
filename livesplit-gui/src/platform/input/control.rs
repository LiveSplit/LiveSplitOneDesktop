//! Primary Control-key policy for the existing non-macOS backends.
//!
//! This module owns no input events or widget state. Callers supply modifier state;
//! other modifiers do not change whether the primary command modifier is active.

use winit::keyboard::ModifiersState;

/// Report Control, independently of Meta, Shift and Alt.
pub fn command_modifier_active(modifiers: ModifiersState) -> bool {
    modifiers.control_key()
}
