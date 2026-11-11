//! macOS wheel policy. Scroll areas scroll through AppKit (`platform::scroll`),
//! so only consumers outside them (such as popup lists) use these values.

use crate::input::MouseScrollDelta;

/// Logical pixels per wheel line, chosen for this application's row heights.
pub(crate) const LINE_DISTANCE: f32 = 56.0;

/// No glide: AppKit animates its own scrolling, and other consumers step.
pub(crate) const GLIDES: bool = false;

pub(crate) fn glides(_delta: &MouseScrollDelta) -> bool {
    false
}
