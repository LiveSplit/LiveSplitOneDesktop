//! AppKit UI preferences, sampled outside drawing and native callbacks.
//!
//! One workspace subscription invalidates the runtime's cached appearance.
//! Native double-click timing is refreshed on notifications and focus/resume;
//! unsupported caret/tooltip queries keep the documented portable defaults.
//! This backend changes application chrome, never authored timer-layout colors.

mod observer;

pub(crate) use crate::platform::os::portable::preferences::{
    ClickPreferences, DEFAULT_CLICKS, DEFAULT_MOTION, DEFAULT_TOOLTIP_DELAY, WindowObserver,
    caret_blink, caret_width, tooltip_delay,
};
use crate::{
    appearance::theme::{Contrast, Motion},
    diagnostics,
    platform::os::portable,
};
use objc2_app_kit::{NSEvent, NSWorkspace};
pub(crate) use observer::Changes;
use std::time::Duration;

pub(crate) fn clicks() -> Option<ClickPreferences> {
    let seconds = NSEvent::doubleClickInterval();
    let clicks = decode_clicks(seconds);

    if clicks.is_none() {
        diagnostics::report(format_args!(
            "Invalid AppKit double-click interval: {seconds} seconds"
        ));
    }

    clicks
}

fn decode_clicks(seconds: f64) -> Option<ClickPreferences> {
    let interval = Duration::try_from_secs_f64(seconds).ok()?;

    // Reject zero as well as non-finite, negative and unrepresentable values.
    // Retain the preceding observation instead of disabling repeated clicks.
    if interval.is_zero() {
        return None;
    }

    // Adopt only the native interval, keeping the fallback's spatial policy.
    let mut clicks = portable::preferences::clicks()?;
    clicks.interval = interval;
    Some(clicks)
}

fn visual() -> (Option<Motion>, Option<Contrast>) {
    let workspace = NSWorkspace::sharedWorkspace();

    let (motion, contrast) = decode_visual(
        workspace.accessibilityDisplayShouldReduceMotion(),
        workspace.accessibilityDisplayShouldIncreaseContrast(),
    );

    (Some(motion), Some(contrast))
}

fn decode_visual(reduce_motion: bool, increase_contrast: bool) -> (Motion, Contrast) {
    // Unlike Windows contrast themes, AppKit requests increased contrast without
    // supplying a replacement palette. Strengthen the chosen Light/Dark theme;
    // disabling the request must restore that same saved/previewed appearance.
    (
        if reduce_motion {
            Motion::Reduced
        } else {
            Motion::Full
        },
        if increase_contrast {
            Contrast::Increased
        } else {
            Contrast::Standard
        },
    )
}

#[cfg(test)]
mod tests {
    use crate::{graphics::Point, platform::os::macos::preferences::*};

    #[test]
    fn native_seconds_preserve_fractional_click_timing_and_logical_distance() {
        for seconds in [0.1, 0.45, 0.625, 1.0] {
            let clicks = decode_clicks(seconds).unwrap();
            let interval = Duration::from_secs_f64(seconds);
            assert_eq!(clicks.interval, interval);

            for scale in [1.0, 1.25, 2.0] {
                let settings = clicks.logical(scale);
                assert!(settings.is_repeat(interval, Point::default(), Point::new(6.0, 0.0)));
                assert!(!settings.is_repeat(interval, Point::default(), Point::new(6.1, 0.0)));
                assert!(!settings.is_repeat(
                    interval + Duration::from_nanos(1),
                    Point::default(),
                    Point::default()
                ));
            }
        }
    }

    #[test]
    fn malformed_native_click_intervals_are_failed_observations() {
        for seconds in [
            0.0,
            -0.1,
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::MAX,
        ] {
            assert!(decode_clicks(seconds).is_none());
        }
    }

    #[test]
    fn accessibility_switches_are_independent_and_can_return_to_standard() {
        assert_eq!(
            decode_visual(false, false),
            (Motion::Full, Contrast::Standard)
        );

        assert_eq!(
            decode_visual(true, false),
            (Motion::Reduced, Contrast::Standard)
        );

        assert_eq!(
            decode_visual(false, true),
            (Motion::Full, Contrast::Increased)
        );

        assert_eq!(
            decode_visual(true, true),
            (Motion::Reduced, Contrast::Increased)
        );
    }

    #[test]
    #[ignore = "reads host AppKit preferences; no windows or setting changes"]
    fn native_queries_return_usable_preferences() {
        let clicks = clicks().expect("AppKit must return a positive finite double-click interval");
        let (motion, contrast) = visual();
        assert!(motion.is_some());
        assert!(contrast.is_some());

        println!(
            "AppKit double-click={:?}, motion={motion:?}, contrast={contrast:?}",
            clicks.interval
        );
    }
}
