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

use crate::input::{MouseScrollDelta, ScrollSource};

#[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod windows;

#[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
use linux as backend;
#[cfg(target_os = "macos")]
use macos as backend;
#[cfg(target_os = "windows")]
use windows as backend;

pub(crate) use backend::{GLIDES, LINE_DISTANCE};
// The GUI's own Windows backend scales wheel notches itself.
#[cfg(win32_backend)]
pub(crate) use backend::{characters_per_notch, lines_per_notch};

/// Whether a wheel delta glides on the following frames rather than landing at
/// once. Callers also honor the style's resolved policy (`GLIDES` and the
/// user's motion preference); this decides only for the event itself.
pub(crate) fn glides(delta: &MouseScrollDelta, source: ScrollSource) -> bool {
    glides_with(delta, source, backend::glides)
}

/// [`glides`] with the platform's policy for wheel deltas as `platform`. Split
/// out because that policy reads the system's wheel settings, which tests
/// must not depend on.
fn glides_with(
    delta: &MouseScrollDelta,
    source: ScrollSource,
    platform: impl FnOnce(&MouseScrollDelta) -> bool,
) -> bool {
    match source {
        // Touchpads scroll smoothly on their own, including their inertia,
        // even when the platform reports their motion in whole lines.
        ScrollSource::Touchpad => false,
        ScrollSource::Wheel | ScrollSource::Unknown => platform(delta),
    }
}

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
    use crate::{
        input::{MouseScrollDelta, ScrollSource},
        platform::input::wheel::{glides_with, line_delta, whole_notches},
    };
    use dpi::PhysicalPosition;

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
    fn touchpads_never_glide_even_in_whole_notches() {
        // Several notches at the common lines-per-notch settings.
        let notches = MouseScrollDelta::LineDelta(0.0, -12.0);

        // Whatever the platform's policy decides for the delta (it reads
        // the system's wheel settings: on Windows, 12 lines are whole
        // notches at 3 lines per notch but not at 5), a touchpad does not
        // glide, while a wheel or an unknown device follows the policy.
        for platform in [true, false] {
            let policy = |delta: &MouseScrollDelta| {
                assert_eq!(*delta, notches);
                platform
            };

            assert!(!glides_with(&notches, ScrollSource::Touchpad, policy));
            assert_eq!(glides_with(&notches, ScrollSource::Wheel, policy), platform);
            assert_eq!(
                glides_with(&notches, ScrollSource::Unknown, policy),
                platform
            );
        }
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
