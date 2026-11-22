//! UI timing fallbacks where a supported native preference query is not adopted.
//!
//! Linux's appearance portal does not standardize caret or tooltip timing, and
//! AppKit has no adopted public query here. Preserve the existing values rather
//! than reading undocumented preferences. This module owns no native observer.

use crate::{
    ClickSettings,
    appearance::theme::{CaretWidth, Motion},
    platform::desktop::preferences::CaretBlink,
};
use std::time::Duration;

// Milliseconds of visible/hidden time, preserving the established portable UI.
const CARET_VISIBLE_MS: u32 = 600;
const CARET_HIDDEN_MS: u32 = 500;
// Preserve the established help delay until this backend adopts a native source.
pub(crate) const DEFAULT_TOOLTIP_DELAY: Duration = Duration::from_millis(450);
// Preserve established control motion where a native source is unavailable.
pub(crate) const DEFAULT_MOTION: Motion = Motion::Full;

// Preserve the established text-selection thresholds until a native source is
// adopted for this backend. Distance is a logical-pixel radius, not a Windows
// physical-pixel rectangle; scaling must not change existing portable behavior.
const DOUBLE_CLICK_RADIUS: f32 = 6.0;
pub(crate) const DEFAULT_CLICKS: ClickPreferences = ClickPreferences {
    interval: Duration::from_millis(450),
};

#[derive(Clone, Copy)]
pub(crate) struct ClickPreferences {
    pub(crate) interval: Duration,
}

impl ClickPreferences {
    pub(crate) fn logical(self, _scale_factor: f64) -> ClickSettings {
        ClickSettings::within_radius(self.interval, DOUBLE_CLICK_RADIUS)
            .unwrap_or(ClickSettings::SINGLE)
    }
}

pub(crate) fn clicks() -> Option<ClickPreferences> {
    Some(DEFAULT_CLICKS)
}

pub(crate) fn tooltip_delay() -> Option<Duration> {
    Some(DEFAULT_TOOLTIP_DELAY)
}

pub(crate) fn caret_blink() -> Option<CaretBlink> {
    Some(
        CaretBlink::from_millis(CARET_VISIBLE_MS, CARET_HIDDEN_MS)
            .expect("portable caret phases are nonzero constants"),
    )
}

pub(crate) fn caret_width() -> Option<CaretWidth> {
    // The appearance portal has no caret-width key. Preserve the established
    // logical width until this backend adopts a supported native preference.
    Some(CaretWidth::DEFAULT)
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
mod observer;

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub(crate) use observer::Changes;
pub(crate) struct WindowObserver;

#[cfg(test)]
mod tests {
    use crate::{graphics::Point, platform::os::portable::preferences::*};

    #[test]
    fn portable_click_limits_keep_their_existing_logical_radius_and_interval() {
        let zero = Point::new(0.0, 0.0);

        for scale in [1.0, 1.25, 1.5, 2.0] {
            let clicks = DEFAULT_CLICKS.logical(scale);
            assert!(clicks.is_repeat(Duration::from_millis(450), zero, Point::new(6.0, 0.0)));
            assert!(!clicks.is_repeat(Duration::from_millis(451), zero, zero));
            assert!(!clicks.is_repeat(Duration::from_millis(450), zero, Point::new(6.1, 0.0)));
        }
    }
}
