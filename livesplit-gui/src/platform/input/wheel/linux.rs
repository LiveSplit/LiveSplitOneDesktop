//! Linux wheel policy: Chrome's distance per wheel click, gliding whole clicks.

use crate::{
    input::MouseScrollDelta,
    platform::input::wheel::{line_delta, whole_notches},
};

/// Logical pixels per wheel line. Winit reports one X11 or Wayland wheel click
/// as one line; Chrome scrolls 120 pixels per click on both: X11 clicks become
/// `kWheelScrollAmount = 120` (ui/events/x/events_x_utils.cc), Wayland's 10
/// axis units per click are scaled to `MouseWheelEvent::kWheelDelta = 120`
/// (ui/ozone/platform/wayland/host/wayland_event_source.cc), and Blink takes
/// those offsets as pixels (ui/events/blink/web_input_event.cc).
pub(crate) const LINE_DISTANCE: f32 = 120.0;

/// Whole wheel clicks glide (see `scroll::Glide`).
pub(crate) const GLIDES: bool = true;

/// One wheel click is one line, so whole lines glide. High resolution wheels
/// report fractions of a click, and touchpads report fractions or pixels.
pub(crate) fn glides(delta: &MouseScrollDelta) -> bool {
    let Some((x, y)) = line_delta(delta) else {
        return false;
    };
    whole_notches(if y != 0.0 { y } else { x }, 1.0)
}
