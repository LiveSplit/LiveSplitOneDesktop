//! Wheel scrolling policy: how far a wheel line scrolls and which wheel deltas
//! glide.
//!
//! This module owns the platform decision only. The motion itself (Chrome's
//! curve and timing) belongs to `scroll::Glide`, and each scroll container
//! decides how far a line or pixel delta moves its content. The style carries
//! whether gliding is on, resolved through the user's motion preference, so
//! reduced motion disables it.
//!
//! Windows and Linux glide whole wheel notches, as Chrome does with smooth
//! scrolling: they would otherwise jump the content by several lines at once.
//! Fine-grained deltas already arrive as a stream of small steps and must not
//! be smoothed a second time: high resolution wheels as fractional lines, and
//! touchpads as pixel deltas including their fling (on Windows through the
//! Win32 backend's DirectManipulation support, as browsers do). macOS scrolls
//! through AppKit.
//!
//! A backend that knows the device reports it as the event's scroll source,
//! and touchpad scrolling never glides. winit cannot tell, so its events have
//! an unknown source and the delta alone decides, as it does for wheels.
//!
//! The distance of a wheel line follows Chrome on Windows and Linux, so a
//! notch scrolls as far as a browser page does; macOS keeps the application's
//! own row-based distance for the consumers outside its AppKit scroll areas.

use crate::interaction::events::{MouseScrollDelta, ScrollSource};

// Linux and every other target share the Linux policy (Chrome's).
cfg_select! {
    target_os = "windows" => {
        mod windows;
        use windows as backend;
    }
    target_os = "macos" => {
        mod macos;
        use macos as backend;
    }
    _ => {
        mod linux;
        use linux as backend;
    }
}

#[cfg(winit_backend)]
pub(crate) use backend::from_winit_lines;
pub(crate) use backend::{GLIDES, LINE_DISTANCE};
// The GUI's own Windows backend scales wheel notches itself.
#[cfg(win32_backend)]
pub(crate) use backend::{characters_per_notch, lines_per_notch};

/// Whether a delta starts a glide when the user's motion preference allows it.
pub(crate) fn glides(delta: &MouseScrollDelta, source: ScrollSource) -> bool {
    if !GLIDES || source == ScrollSource::Touchpad {
        return false;
    }

    // Prefer vertical motion for diagonal events, as scroll areas do. Using
    // the steps from this event also avoids reading Windows preferences again
    // after translation, when the setting may already have changed.
    match *delta {
        MouseScrollDelta::LineDelta { steps: (x, y), .. } => {
            let steps = if y != 0.0 { y } else { x };
            let nearest = steps.round();
            nearest != 0.0 && (steps - nearest).abs() < NOTCH_EPSILON
        }
        MouseScrollDelta::PixelDelta(_) => false,
    }
}

/// Tolerance for a whole wheel notch after the device's unit conversion.
/// Even one Windows wheel unit (1/120 of a notch) exceeds this tolerance.
const NOTCH_EPSILON: f64 = 1e-3;

#[cfg(test)]
mod tests {
    use crate::{
        interaction::events::{MouseScrollDelta, ScrollSource},
        platform::input::wheel::{GLIDES, glides},
    };
    use dpi::PhysicalPosition;

    #[test]
    fn only_whole_wheel_notches_glide_on_platforms_with_gliding() {
        for (steps, whole) in [
            (0.0, false),
            (0.0001, false),
            (1.0 / 120.0, false),
            (-0.5, false),
            (1.0, true),
            (-2.0, true),
        ] {
            // At four lines per notch, even an integral line distance can
            // be fine-grained wheel input. Check both axes.
            let lines = (4.0 * steps) as f32;
            for delta in [
                MouseScrollDelta::LineDelta {
                    lines: (0.0, lines),
                    steps: (0.0, steps),
                },
                MouseScrollDelta::LineDelta {
                    lines: (lines, 0.0),
                    steps: (steps, 0.0),
                },
            ] {
                for source in [ScrollSource::Wheel, ScrollSource::Unknown] {
                    assert_eq!(glides(&delta, source), GLIDES && whole);
                }
                assert!(!glides(&delta, ScrollSource::Touchpad));
            }
        }

        let pixels = MouseScrollDelta::PixelDelta(PhysicalPosition::new(0.0, 4.0));
        assert!(!glides(&pixels, ScrollSource::Wheel));
    }
}
