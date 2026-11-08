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
//! Fine-grained deltas (precision touchpads, high resolution wheels) already
//! arrive as a stream of small steps, including the touchpad's inertia, and
//! must not be smoothed a second time. macOS scrolls through AppKit.
//!
//! The distance of a wheel line follows Chrome on Windows and Linux, so a
//! notch scrolls as far as a browser page does; macOS keeps the application's
//! own row-based distance for the consumers outside its AppKit scroll areas.

#[cfg(any(not(target_os = "macos"), test))]
use winit::event::MouseScrollDelta;

#[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod windows;

#[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
pub(crate) use linux::{GLIDES, LINE_DISTANCE, glides};
#[cfg(target_os = "macos")]
pub(crate) use macos::{GLIDES, LINE_DISTANCE, glides};
#[cfg(target_os = "windows")]
pub(crate) use windows::{GLIDES, LINE_DISTANCE, glides};

/// Tolerance for recognizing a whole number of notches in a line delta. Winit
/// divides the raw wheel delta by `WHEEL_DELTA` and multiplies by the lines
/// per notch in `f32`; a fine-grained delta is at least one raw unit (1/120 of
/// a notch) away from a whole number, far beyond this rounding error.
#[cfg(any(not(target_os = "macos"), test))]
const NOTCH_EPSILON: f32 = 1e-3;

/// Whether a line delta is a whole, nonzero number of notches of `per_notch`
/// lines each.
#[cfg(any(not(target_os = "macos"), test))]
fn whole_notches(lines: f32, per_notch: f32) -> bool {
    if per_notch <= 0.0 || lines == 0.0 {
        return false;
    }
    let notches = lines / per_notch;
    (notches - notches.round()).abs() < NOTCH_EPSILON
}

/// The line delta of a wheel event, or None for any other delta unit.
#[cfg(any(not(target_os = "macos"), test))]
fn line_delta(delta: &MouseScrollDelta) -> Option<(f32, f32)> {
    match *delta {
        MouseScrollDelta::LineDelta(x, y) => Some((x, y)),
        // Pixel deltas come from devices that already scroll smoothly; a
        // future delta unit glides only once its conversion is known.
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{line_delta, whole_notches};
    use winit::{dpi::PhysicalPosition, event::MouseScrollDelta};

    #[test]
    fn whole_notches_glide_but_fine_steps_do_not() {
        // Three lines per notch: one and two notches, up or down.
        for lines in [3.0, -3.0, 6.0, -6.0] {
            assert!(whole_notches(lines, 3.0), "{lines}");
        }
        // A precision touchpad's raw delta of 40 or 1 unit.
        for lines in [1.0, 3.0 / 120.0, -0.5] {
            assert!(!whole_notches(lines, 3.0), "{lines}");
        }
        assert!(!whole_notches(0.0, 3.0));
        assert!(!whole_notches(3.0, 0.0));
    }

    #[test]
    fn pixel_deltas_have_no_line_delta() {
        assert_eq!(
            line_delta(&MouseScrollDelta::LineDelta(0.0, -3.0)),
            Some((0.0, -3.0))
        );
        assert_eq!(
            line_delta(&MouseScrollDelta::PixelDelta(PhysicalPosition::new(
                0.0, 4.0
            ))),
            None
        );
    }
}
