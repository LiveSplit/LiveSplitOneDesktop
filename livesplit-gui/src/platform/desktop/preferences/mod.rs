//! OS preference observation and cached UI policy for one runtime.
//!
//! Backends own native queries and change notifications; the runner decides when
//! to refresh windows. No preference is process-global, and callers must retain
//! each window observer until before its UI-thread window is released.

mod caret;

pub(crate) use crate::platform::preferences_backend::{
    ClickPreferences, DEFAULT_TOOLTIP_DELAY, WindowObserver,
};
use crate::{
    BackgroundExecutor, ClickSettings, PopupCommandQueue,
    appearance::theme::{CaretWidth, Contrast, Motion},
    host::wake::WakeHandle,
    platform::{backend::NativeWindow, preferences_backend},
};
pub(crate) use caret::CaretBlink;
use std::time::Duration;

/// Own the last successful observation, independently of paint and frame rate.
pub(crate) struct Monitor {
    changes: preferences_backend::Changes,
    caret_blink: CaretBlink,
    caret_width: CaretWidth,
    tooltip_delay: Duration,
    clicks: ClickPreferences,
    motion: Motion,
    contrast: Contrast,
}

/// Publish independently successful observations; one failed query must not
/// prevent unrelated preferences from changing in the same notification batch.
pub(crate) struct Update {
    pub(crate) caret_blink: Option<CaretBlink>,
    pub(crate) caret_width: Option<CaretWidth>,
    pub(crate) tooltip_delay: Option<Duration>,
    pub(crate) motion: Option<Motion>,
    pub(crate) contrast: Option<Contrast>,
}

impl Monitor {
    pub(crate) fn new(wake: WakeHandle) -> Self {
        let changes = preferences_backend::Changes::new(wake);
        let (motion, contrast) = changes.visual();
        Self {
            changes,
            // Until a successful first query, a visible steady caret is safer
            // than guessing whether the user has disabled blinking.
            caret_blink: preferences_backend::caret_blink().unwrap_or(CaretBlink::STEADY),
            caret_width: preferences_backend::caret_width().unwrap_or_default(),
            tooltip_delay: preferences_backend::tooltip_delay().unwrap_or(DEFAULT_TOOLTIP_DELAY),
            clicks: preferences_backend::clicks().unwrap_or(preferences_backend::DEFAULT_CLICKS),
            // Backends distinguish a failed native query from an unsupported
            // facility when choosing initial policy. Later failures retain the
            // last successful observation instead of reverting to this fallback.
            motion: motion.unwrap_or(preferences_backend::DEFAULT_MOTION),
            contrast: contrast.unwrap_or(Contrast::Standard),
        }
    }

    /// Start native subscriptions on the caller's existing background executor.
    /// Construction alone starts no worker; native harnesses can omit the service.
    pub(crate) fn start(&mut self, executor: BackgroundExecutor) {
        self.changes.start(executor);
    }

    pub(crate) fn caret_blink(&self) -> CaretBlink {
        self.caret_blink
    }

    pub(crate) fn caret_width(&self) -> CaretWidth {
        self.caret_width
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

    pub(crate) fn contrast(&self) -> Contrast {
        self.contrast
    }

    pub(crate) fn observe_window(&self, window: NativeWindow) -> Option<WindowObserver> {
        self.changes.observe_window(window)
    }

    /// Query only after a native notification, resume or focus acquisition. A
    /// failed query keeps the last observation instead of changing behavior.
    pub(crate) fn refresh(&mut self, force: bool) -> Option<Update> {
        self.changes.refresh(force);
        self.refresh_observations(
            force,
            preferences_backend::caret_blink,
            preferences_backend::tooltip_delay,
            preferences_backend::clicks,
            preferences_backend::Changes::visual,
            preferences_backend::caret_width,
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
        read_visual: impl FnOnce(&preferences_backend::Changes) -> (Option<Motion>, Option<Contrast>),
        read_width: impl FnOnce() -> Option<CaretWidth>,
    ) -> Option<Update> {
        let changed = self.changes.take_changed();

        if !force && !changed {
            return None;
        }

        let caret_blink = accept_observation(&mut self.caret_blink, read_caret());
        let caret_width = accept_observation(&mut self.caret_width, read_width());
        let tooltip_delay = accept_observation(&mut self.tooltip_delay, read_tooltip());
        let (observed_motion, observed_contrast) = read_visual(&self.changes);
        let motion = accept_observation(&mut self.motion, observed_motion);
        let contrast = accept_observation(&mut self.contrast, observed_contrast);

        // Click limits affect the next input event, not any currently visible
        // content. Publish successful reads without requesting a frame or a new
        // deadline; a failed query retains the preceding observation.
        if let Some(clicks) = read_clicks() {
            self.clicks = clicks;
        }

        (caret_blink.is_some()
            || caret_width.is_some()
            || tooltip_delay.is_some()
            || motion.is_some()
            || contrast.is_some())
        .then_some(Update {
            caret_blink,
            caret_width,
            tooltip_delay,
            motion,
            contrast,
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

impl PopupCommandQueue {
    /// Create an independent queue before application/widget construction, then
    /// move it into run_application after supplying producer clones to content.
    pub fn new() -> Self {
        Self::with_tooltip_delay(DEFAULT_TOOLTIP_DELAY)
    }
}

impl Default for PopupCommandQueue {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        appearance::theme::ContrastColors, graphics::Color, platform::desktop::preferences::*,
    };

    fn monitor() -> Monitor {
        Monitor {
            changes: preferences_backend::Changes::new(WakeHandle::from_callback(|| {
                panic!("windowless preference fixtures receive no native notification");
            })),
            caret_blink: CaretBlink::STEADY,
            caret_width: CaretWidth::DEFAULT,
            tooltip_delay: Duration::from_millis(500),
            clicks: preferences_backend::DEFAULT_CLICKS,
            motion: Motion::Full,
            contrast: Contrast::Standard,
        }
    }

    #[test]
    fn caret_width_changes_publish_once_and_failed_queries_keep_the_last_width() {
        let mut monitor = monitor();
        let wide = CaretWidth::new(8).unwrap();

        let refresh = |monitor: &mut Monitor, width| {
            monitor.refresh_observations(
                true,
                || None,
                || None,
                || None,
                |_| (None, None),
                || width,
            )
        };

        assert_eq!(
            refresh(&mut monitor, Some(wide)).unwrap().caret_width,
            Some(wide)
        );

        assert_eq!(monitor.caret_width(), wide);
        assert!(refresh(&mut monitor, Some(wide)).is_none());
        assert!(refresh(&mut monitor, None).is_none());
        assert_eq!(monitor.caret_width(), wide);
        assert_eq!(monitor.caret_blink(), CaretBlink::STEADY);

        assert_eq!(
            refresh(&mut monitor, Some(CaretWidth::DEFAULT))
                .unwrap()
                .caret_width,
            Some(CaretWidth::DEFAULT)
        );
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
                    |_| panic!("idle must not query motion settings"),
                    || panic!("idle must not query caret width"),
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
            .refresh_observations(
                true,
                || None,
                || Some(delay),
                || None,
                |_| (None, None),
                || None,
            )
            .unwrap();
        assert_eq!(update.caret_blink, None);
        assert_eq!(update.tooltip_delay, Some(delay));
        assert_eq!(monitor.caret_blink(), CaretBlink::STEADY);
        assert_eq!(monitor.tooltip_delay(), delay);

        let update = monitor
            .refresh_observations(
                true,
                || Some(blink),
                || None,
                || None,
                |_| (None, None),
                || None,
            )
            .unwrap();
        assert_eq!(update.caret_blink, Some(blink));
        assert_eq!(update.tooltip_delay, None);
        assert_eq!(monitor.caret_blink(), blink);
        assert_eq!(monitor.tooltip_delay(), delay);

        assert!(
            monitor
                .refresh_observations(
                    true,
                    || Some(blink),
                    || Some(delay),
                    || None,
                    |_| (None, None),
                    || None,
                )
                .is_none()
        );

        assert!(
            monitor
                .refresh_observations(true, || None, || None, || None, |_| (None, None), || None)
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
                .refresh_observations(
                    true,
                    || None,
                    || None,
                    || Some(clicks),
                    |_| (None, None),
                    || None,
                )
                .is_none()
        );

        assert_eq!(monitor.clicks(1.25), clicks.logical(1.25));

        assert!(
            monitor
                .refresh_observations(true, || None, || None, || None, |_| (None, None), || None)
                .is_none()
        );

        assert_eq!(monitor.clicks(1.25), clicks.logical(1.25));
    }

    #[test]
    fn motion_changes_publish_once_and_query_failures_retain_the_last_value() {
        let mut monitor = monitor();
        let update = monitor
            .refresh_observations(
                true,
                || None,
                || None,
                || None,
                |_| (Some(Motion::Reduced), None),
                || None,
            )
            .unwrap();
        assert_eq!(update.motion, Some(Motion::Reduced));
        assert_eq!(monitor.motion(), Motion::Reduced);

        assert!(
            monitor
                .refresh_observations(true, || None, || None, || None, |_| (None, None), || None)
                .is_none()
        );

        assert_eq!(monitor.motion(), Motion::Reduced);

        assert!(
            monitor
                .refresh_observations(
                    true,
                    || None,
                    || None,
                    || None,
                    |_| (Some(Motion::Reduced), None),
                    || None,
                )
                .is_none()
        );

        assert_eq!(
            monitor
                .refresh_observations(
                    true,
                    || None,
                    || None,
                    || None,
                    |_| (Some(Motion::Full), None),
                    || None,
                )
                .unwrap()
                .motion,
            Some(Motion::Full)
        );
    }

    #[test]
    fn contrast_observations_distinguish_disabled_from_failed_queries() {
        let mut monitor = monitor();

        let colors = ContrastColors {
            canvas: Color::BLACK,
            text: Color::WHITE,
            button: Color::BLACK,
            button_text: Color::WHITE,
            highlight: Color::YELLOW,
            highlight_text: Color::BLACK,
            disabled_text: Color::GRAY,
            link: Color::CYAN,
        };

        let contrast = Contrast::Forced(colors);
        let update = monitor
            .refresh_observations(
                true,
                || None,
                || None,
                || None,
                |_| (None, Some(contrast)),
                || None,
            )
            .unwrap();
        assert_eq!(update.contrast, Some(contrast));

        assert!(
            monitor
                .refresh_observations(true, || None, || None, || None, |_| (None, None), || None)
                .is_none()
        );

        assert_eq!(monitor.contrast(), contrast);
        let update = monitor
            .refresh_observations(
                true,
                || None,
                || None,
                || None,
                |_| (Some(Motion::Reduced), Some(Contrast::Standard)),
                || None,
            )
            .unwrap();
        assert_eq!(update.contrast, Some(Contrast::Standard));
        assert_eq!(update.motion, Some(Motion::Reduced));
        assert_eq!(monitor.contrast(), Contrast::Standard);
    }
}
