//! OS preference observation and cached UI timing/input limits for one runtime.
//!
//! Backends own native queries and change notifications; the runner decides when
//! to refresh windows. No preference is process-global, and callers must retain
//! each window observer until before its UI-thread window is released.

mod caret;

pub(crate) use crate::platform::preferences_backend::{
    ClickPreferences, DEFAULT_TOOLTIP_DELAY, WindowObserver,
};
use crate::{ClickSettings, platform::preferences_backend, theme::Motion, wake::WakeHandle};
pub(crate) use caret::CaretBlink;
use std::{rc::Rc, time::Duration};
use winit::window::Window;

/// Own the last successful observation, independently of paint and frame rate.
pub(crate) struct Monitor {
    changes: preferences_backend::Changes,
    caret_blink: CaretBlink,
    tooltip_delay: Duration,
    clicks: ClickPreferences,
    motion: Motion,
}

/// Publish independently successful observations; one failed query must not
/// prevent unrelated preferences from changing in the same notification batch.
pub(crate) struct Update {
    pub(crate) caret_blink: Option<CaretBlink>,
    pub(crate) tooltip_delay: Option<Duration>,
    pub(crate) motion: Option<Motion>,
}

impl Monitor {
    pub(crate) fn new(wake: WakeHandle) -> Self {
        Self {
            changes: preferences_backend::Changes::new(wake),
            // Until a successful first query, a visible steady caret is safer
            // than guessing whether the user has disabled blinking.
            caret_blink: preferences_backend::caret_blink().unwrap_or(CaretBlink::STEADY),
            tooltip_delay: preferences_backend::tooltip_delay().unwrap_or(DEFAULT_TOOLTIP_DELAY),
            clicks: preferences_backend::clicks().unwrap_or(preferences_backend::DEFAULT_CLICKS),
            // A failed initial query must not opt a motion-sensitive user into
            // decorative animation. Later failures retain the last observation.
            motion: preferences_backend::motion().unwrap_or(Motion::Reduced),
        }
    }

    pub(crate) fn caret_blink(&self) -> CaretBlink {
        self.caret_blink
    }

    pub(crate) fn tooltip_delay(&self) -> Duration {
        self.tooltip_delay
    }

    pub(crate) fn clicks(&self, scale_factor: f64) -> ClickSettings {
        self.clicks.logical(scale_factor)
    }

    pub(crate) fn motion(&self) -> Motion {
        self.motion
    }

    pub(crate) fn observe_window(&self, window: Rc<dyn Window>) -> Option<WindowObserver> {
        self.changes.observe_window(window)
    }

    /// Query only after a native notification, resume or focus acquisition. A
    /// failed query keeps the last observation instead of changing behavior.
    pub(crate) fn refresh(&mut self, force: bool) -> Option<Update> {
        self.refresh_observations(
            force,
            preferences_backend::caret_blink,
            preferences_backend::tooltip_delay,
            preferences_backend::clicks,
            preferences_backend::motion,
        )
    }

    // Keep query admission testable without observing the host's preferences.
    // Production passes concrete functions; this stores no callbacks and adds
    // neither dynamic dispatch nor another task to the event loop.
    fn refresh_observations(
        &mut self,
        force: bool,
        read_caret: impl FnOnce() -> Option<CaretBlink>,
        read_tooltip: impl FnOnce() -> Option<Duration>,
        read_clicks: impl FnOnce() -> Option<ClickPreferences>,
        read_motion: impl FnOnce() -> Option<Motion>,
    ) -> Option<Update> {
        let changed = self.changes.take_changed();

        if !force && !changed {
            return None;
        }

        let caret_blink = accept_observation(&mut self.caret_blink, read_caret());
        let tooltip_delay = accept_observation(&mut self.tooltip_delay, read_tooltip());
        let motion = accept_observation(&mut self.motion, read_motion());

        // Click limits affect the next input event, not any currently visible
        // content. Publish successful reads without requesting a frame or a new
        // deadline; a failed query retains the preceding observation.
        if let Some(clicks) = read_clicks() {
            self.clicks = clicks;
        }

        (caret_blink.is_some() || tooltip_delay.is_some() || motion.is_some()).then_some(Update {
            caret_blink,
            tooltip_delay,
            motion,
        })
    }
}

fn accept_observation<T: Copy + Eq>(current: &mut T, observed: Option<T>) -> Option<T> {
    let next = observed?;

    if *current == next {
        return None;
    }

    *current = next;
    Some(next)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn monitor() -> Monitor {
        Monitor {
            changes: preferences_backend::Changes::new(WakeHandle::from_callback(|| {
                panic!("windowless preference fixtures receive no native notification");
            })),
            caret_blink: CaretBlink::STEADY,
            tooltip_delay: Duration::from_millis(500),
            clicks: preferences_backend::DEFAULT_CLICKS,
            motion: Motion::Full,
        }
    }

    #[test]
    fn an_idle_refresh_does_not_query_any_native_preference() {
        let mut monitor = monitor();
        assert!(
            monitor
                .refresh_observations(
                    false,
                    || panic!("idle must not query caret settings"),
                    || panic!("idle must not query tooltip settings"),
                    || panic!("idle must not query click settings"),
                    || panic!("idle must not query motion settings"),
                )
                .is_none()
        );
    }

    #[test]
    fn failed_queries_preserve_observations_without_blocking_other_updates() {
        let mut monitor = monitor();
        let delay = Duration::from_millis(250);
        let blink = CaretBlink::from_millis(700, 700).unwrap();
        let update = monitor
            .refresh_observations(true, || None, || Some(delay), || None, || None)
            .unwrap();
        assert_eq!(update.caret_blink, None);
        assert_eq!(update.tooltip_delay, Some(delay));
        assert_eq!(monitor.caret_blink(), CaretBlink::STEADY);
        assert_eq!(monitor.tooltip_delay(), delay);

        let update = monitor
            .refresh_observations(true, || Some(blink), || None, || None, || None)
            .unwrap();
        assert_eq!(update.caret_blink, Some(blink));
        assert_eq!(update.tooltip_delay, None);
        assert_eq!(monitor.caret_blink(), blink);
        assert_eq!(monitor.tooltip_delay(), delay);
        assert!(
            monitor
                .refresh_observations(true, || Some(blink), || Some(delay), || None, || None)
                .is_none()
        );
        assert!(
            monitor
                .refresh_observations(true, || None, || None, || None, || None)
                .is_none()
        );
    }

    #[test]
    fn changed_click_limits_need_no_frame_and_failed_queries_keep_them() {
        let mut monitor = monitor();
        let mut clicks = preferences_backend::DEFAULT_CLICKS;
        clicks.interval = Duration::from_millis(900);
        assert!(
            monitor
                .refresh_observations(true, || None, || None, || Some(clicks), || None)
                .is_none()
        );
        assert_eq!(monitor.clicks(1.25), clicks.logical(1.25));
        assert!(
            monitor
                .refresh_observations(true, || None, || None, || None, || None)
                .is_none()
        );
        assert_eq!(monitor.clicks(1.25), clicks.logical(1.25));
    }

    #[test]
    fn motion_changes_publish_once_and_query_failures_retain_the_last_value() {
        let mut monitor = monitor();
        let update = monitor
            .refresh_observations(true, || None, || None, || None, || Some(Motion::Reduced))
            .unwrap();
        assert_eq!(update.motion, Some(Motion::Reduced));
        assert_eq!(monitor.motion(), Motion::Reduced);
        assert!(
            monitor
                .refresh_observations(true, || None, || None, || None, || None)
                .is_none()
        );
        assert_eq!(monitor.motion(), Motion::Reduced);
        assert!(
            monitor
                .refresh_observations(true, || None, || None, || None, || Some(Motion::Reduced))
                .is_none()
        );
        assert_eq!(
            monitor
                .refresh_observations(true, || None, || None, || None, || Some(Motion::Full))
                .unwrap()
                .motion,
            Some(Motion::Full)
        );
    }
}
