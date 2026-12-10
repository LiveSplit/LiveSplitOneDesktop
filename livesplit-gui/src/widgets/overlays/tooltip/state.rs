//! Tooltip hover state, popup requests, geometry and deadlines shared by controls.
//!
//! This owns no child widget or application policy. Callers forward owner-local
//! events, measure text after content changes, and keep the weak popup producer
//! on its originating UI thread. Native owner handles are borrowed per request.
//! The injected producer supplies cached timing for System delays, independently
//! of paint/measurement. Hover instants survive preference changes without reset.

use crate::{
    FontContext, FrameRequest, Window, diagnostics,
    graphics::{Rect, text::LayoutFonts},
    widgets::{
        Event, OverlayProducer, TooltipStyle,
        overlays::{
            source::PopupSourceId,
            tooltip::{TooltipPopupRequest, geometry, label::Help},
        },
    },
};
use std::time::Instant;

pub(crate) struct State {
    pub(crate) text: String,
    pub(crate) style: TooltipStyle,
    pub(crate) rect: Rect,
    pub(crate) popup_size: (f32, f32),
    pub(crate) hovered: bool,
    pub(crate) popup_visible: bool,
    pub(crate) hover_started_at: Option<Instant>,
    popup_source_id: PopupSourceId,
    // Supplied by the originating consumer; no ambient queue or strong owner.
    popups: OverlayProducer,
    // One bounded allocation when help is first measured or its content changes;
    // keeping the cache indirect avoids inflating every wrapper/container variant.
    measurement: Option<Box<(LayoutFonts, TooltipStyle)>>,
}

/// One immediate tooltip for a composite control's icon-only targets. Layout
/// supplies the fonts once; moving between targets only shapes the active label.
/// The shared tooltip state owns timing, native requests and cancellation.
pub(crate) struct IconHelp {
    pub(crate) state: State,
    fonts: Option<FontContext>,
}

impl IconHelp {
    pub(crate) fn new(style: TooltipStyle, popups: &OverlayProducer) -> Self {
        Self {
            state: State::new("", style.for_icon(), popups),
            fonts: None,
        }
    }

    pub(crate) fn prepare(&mut self, fonts: &FontContext) {
        if self
            .fonts
            .as_ref()
            .is_none_or(|old| !old.shares_resources(fonts))
        {
            self.fonts = Some(fonts.clone());
            if !self.state.text.is_empty() {
                self.state.measure(fonts);
            }
        }
    }

    pub(crate) fn set_target(&mut self, rect: Rect, label: &str) {
        self.state.set_rect(rect);
        self.state.set_text(label);
        if !label.is_empty()
            && let Some(fonts) = &self.fonts
        {
            self.state.measure(fonts);
        }
    }
}

impl State {
    pub(crate) fn new(
        text: impl Into<String>,
        style: TooltipStyle,
        popups: &OverlayProducer,
    ) -> Self {
        Self {
            text: text.into(),
            style,
            rect: Rect::new_empty(),
            popup_size: (0.0, 0.0),
            hovered: false,
            popup_visible: false,
            hover_started_at: None,
            popup_source_id: PopupSourceId::new(),
            popups: popups.clone(),
            measurement: None,
        }
    }

    fn has_measured_text(&self) -> bool {
        !self.text.is_empty() && self.popup_size.0 > 0.0 && self.popup_size.1 > 0.0
    }

    fn popup_request(&self, window: &Window) -> Option<TooltipPopupRequest> {
        if !self.has_measured_text() {
            return None;
        }

        Some(TooltipPopupRequest::new(
            self.text.clone(),
            self.style.clone(),
            self.rect,
            self.popup_size,
            window.surface_screen_position(),
            window.scale_factor(),
        ))
    }

    fn open_tooltip(&mut self, window: &Window) -> bool {
        let Some(request) = self.popup_request(window) else {
            self.popup_visible = false;
            return false;
        };

        if let Err(error) =
            self.popups
                .request_tooltip_open(self.popup_source_id.clone(), window.id(), request)
        {
            diagnostics::report(format_args!("Failed to request widget tooltip: {error}"));
            self.popup_visible = false;
            return false;
        }

        self.popup_visible = true;
        true
    }

    pub(crate) fn close_tooltip(&mut self) -> bool {
        let changed = self.popup_visible;

        if changed {
            if let Err(error) = self.popups.request_popup_close(&self.popup_source_id) {
                diagnostics::report(format_args!(
                    "Failed to request widget tooltip close: {error}"
                ));
            }

            self.popup_visible = false;
        }

        changed
    }

    /// Reuse storage while live caller text is unchanged. Closing a visible old
    /// label prevents a language change from leaving stale popup content around.
    pub(crate) fn set_text(&mut self, text: &str) -> bool {
        self.set_help(Help::new(None, text))
    }

    pub(crate) fn set_help(&mut self, help: Help<'_>) -> bool {
        if help.matches(&self.text) {
            return false;
        }

        self.close_tooltip();
        help.write_to(&mut self.text);
        self.popup_size = (0.0, 0.0);
        self.measurement = None;
        true
    }

    /// Retire a disappearing inline target, including its old hit rectangle.
    /// Passive pointer refresh after scrolling can then arm the actual new target.
    pub(crate) fn clear_target(&mut self) -> bool {
        let changed = self.handle_event(Event::CursorLeft) | self.set_text("");
        self.rect = Rect::new_empty();
        changed
    }

    pub(crate) fn set_rect(&mut self, rect: Rect) {
        if self.rect != rect {
            self.handle_event(Event::CursorLeft);
            self.rect = rect;
        }
    }

    pub(crate) fn start_hover(&mut self, now: Instant) {
        self.hover_started_at = Some(now);
    }

    fn hover_deadline(&self) -> Option<Instant> {
        self.style
            .delay
            .deadline(self.hover_started_at?, self.popups.tooltip_delay())
    }

    pub(crate) fn show_if_due(&mut self, now: Instant, window: &Window) -> bool {
        self.frame_request().deadline.is_some_and(|at| now >= at) && self.open_tooltip(window)
    }

    pub(crate) fn handle_event(&mut self, event: Event<'_>) -> bool {
        let mut changed = false;

        match event {
            Event::Focused(false) | Event::WindowFocused(false) | Event::CursorLeft => {
                self.hovered = false;
                self.hover_started_at = None;
                changed |= self.close_tooltip();
            }
            Event::PointerPosition { position } => {
                let hovered = self.rect.contains_point_inclusive(position);

                if hovered && !self.hovered {
                    self.start_hover(Instant::now());
                } else if !hovered {
                    self.hover_started_at = None;
                    changed |= self.close_tooltip();
                }

                self.hovered = hovered;
            }
            Event::CursorMoved { position, window } => {
                let was_hovered = self.hovered;
                self.hovered = self.rect.contains_point_inclusive(position);

                if self.hovered {
                    if !was_hovered {
                        self.start_hover(Instant::now());
                    }

                    if self
                        .style
                        .delay
                        .resolve(self.popups.tooltip_delay())
                        .is_zero()
                        && !self.popup_visible
                    {
                        changed |= self.open_tooltip(window);
                    }
                } else if was_hovered {
                    self.hover_started_at = None;
                    changed |= self.close_tooltip();
                }
            }
            Event::Frame { now, window, .. } => {
                changed |= self.show_if_due(now, window);
            }

            Event::MouseInput { .. }
            | Event::KeyboardInput(_)
            | Event::NativeText(_)
            | Event::Edit { .. }
            | Event::ContextMenu { .. }
            | Event::Ime(_)
            | Event::ModifiersChanged(_)
            | Event::MouseWheel { .. } => {
                if !self.hovered {
                    self.hover_started_at = None;
                    changed |= self.close_tooltip();
                }
            }
            Event::InspectLabel(_)
            | Event::Scroll { .. }
            | Event::FileDrop(_)
            | Event::TextDrop(_)
            | Event::TextMoved(_)
            | Event::Focused(true)
            | Event::WindowFocused(true)
            | Event::SelectionActive(_)
            | Event::PresentNativeText(_)
            | Event::PresentNativeSwitches(_)
            | Event::NativeSwitchActivated(_)
            | Event::Navigate(_)
            | Event::PopupResult(_) => {}
        }

        changed
    }

    pub(crate) fn frame_request(&self) -> FrameRequest {
        // Only schedule work that can produce a popup. Otherwise an elapsed
        // hover deadline would rearm the event loop immediately forever while
        // popup_request keeps rejecting absent or not-yet-measured help. Keep
        // the hover start so measurement can resume the same delay without
        // requiring another pointer event.
        FrameRequest::deadline(
            if self.hovered && !self.popup_visible && self.has_measured_text() {
                self.hover_deadline()
            } else {
                None
            },
        )
    }

    pub(crate) fn measure(&mut self, fonts: &FontContext) {
        // Help is usually unchanged while a timer or caret is animating. Cache
        // shaping by immutable font resources and style; actual text changes
        // invalidate it in set_text without copying strings on the steady path.
        if self
            .measurement
            .as_deref()
            .is_some_and(|(cached_fonts, style)| {
                cached_fonts.matches(fonts) && style == &self.style
            })
        {
            return;
        }

        // An open popup keeps the size it was requested with. New fonts (such
        // as another UI locale's fallback) or a new style can wrap the help
        // differently, so close it, as for new text; hovering reopens it at
        // the new size.
        if self.measurement.is_some() {
            self.close_tooltip();
        }

        self.popup_size = geometry::measure(fonts, &self.text, &self.style);
        self.measurement = Some(Box::new((LayoutFonts::new(fonts), self.style.clone())));
    }
}

#[cfg(test)]
mod tests {
    //! Cache invalidation and idle scheduling use explicit text, style and font
    //! owners. CPU shaping and supplied hover instants need no native windows.

    use crate::{
        PopupCommandQueue,
        appearance::theme::Appearance,
        graphics::text::FontMgr,
        widgets::{TooltipDelay, overlays::tooltip::state::*},
    };
    use std::time::Duration;

    // A past hover deadline reproduces immediate event-loop rearming without
    // sleeping or needing a native Frame event.
    const ELAPSED_HOVER: Duration = Duration::from_secs(1);
    // Logical-pixel bounds provide an interior pointer target without native layout.
    const TARGET_WIDTH: f32 = 40.0;
    const TARGET_HEIGHT: f32 = 20.0;

    #[test]
    fn new_font_inputs_close_a_visible_tooltip_for_remeasuring() {
        let fonts = FontContext::new(FontMgr::new());
        let queue = PopupCommandQueue::new();
        let mut state = State::new("help", Appearance::Dark.tooltip_style(), &queue.producer());
        state.measure(&fonts);
        state.popup_visible = true;

        // Unchanged inputs keep it open.
        state.measure(&fonts);
        assert!(state.popup_visible);

        fonts.set_locale("ja-JP");
        state.measure(&fonts);
        assert!(
            !state.popup_visible,
            "the popup's requested size may be stale"
        );
        assert!(state.has_measured_text());
    }

    #[test]
    fn scrolling_retargets_passive_hover_without_requiring_mouse_motion() {
        use crate::interaction::events::{MouseScrollDelta, ScrollSource, TouchPhase};

        let fonts = FontContext::new(FontMgr::new());
        let commands = PopupCommandQueue::new();

        let mut old = State::new(
            "fixture.old",
            Appearance::Dark.tooltip_style(),
            &commands.producer(),
        );

        let mut current = State::new(
            "fixture.current",
            Appearance::Dark.tooltip_style(),
            &commands.producer(),
        );

        let rect = Rect::from_wh(TARGET_WIDTH, TARGET_HEIGHT);
        let point = rect.center();
        old.set_rect(rect);
        old.measure(&fonts);
        old.handle_event(Event::PointerPosition { position: point });
        old.popup_visible = true;
        let delta = MouseScrollDelta::wheel_steps(0.0, -1.0);
        old.handle_event(Event::MouseWheel {
            delta: &delta,
            phase: TouchPhase::Moved,
            source: ScrollSource::Unknown,
        });

        // Wheel input alone may hit a scroll limit. Only moved geometry should
        // retire this target; otherwise no redraw may occur to rearm its timer.
        assert!(old.popup_visible);

        old.set_rect(rect.with_offset((0.0, -TARGET_HEIGHT * 2.0)));
        assert!(!old.popup_visible);
        assert!(old.frame_request().deadline.is_none());

        current.set_rect(rect);
        current.measure(&fonts);
        old.handle_event(Event::PointerPosition { position: point });
        current.handle_event(Event::PointerPosition { position: point });

        assert!(old.frame_request().deadline.is_none());
        assert!(current.frame_request().deadline.is_some());
    }

    #[test]
    fn wheel_without_geometry_change_preserves_pending_and_visible_help() {
        use crate::interaction::events::{MouseScrollDelta, ScrollSource, TouchPhase};

        let fonts = FontContext::new(FontMgr::new());
        let commands = PopupCommandQueue::new();
        let delta = MouseScrollDelta::wheel_steps(0.0, -1.0);

        for visible in [false, true] {
            let mut state = State::new(
                "fixture.help",
                Appearance::Dark.tooltip_style(),
                &commands.producer(),
            );

            let rect = Rect::from_wh(TARGET_WIDTH, TARGET_HEIGHT);
            state.set_rect(rect);
            state.measure(&fonts);
            state.handle_event(Event::PointerPosition {
                position: rect.center(),
            });
            state.popup_visible = visible;
            let deadline = state.frame_request().deadline;

            assert!(!state.handle_event(Event::MouseWheel {
                delta: &delta,
                phase: TouchPhase::Moved,
                source: ScrollSource::Unknown,
            }));
            assert!(state.hovered);
            assert_eq!(state.popup_visible, visible);
            assert_eq!(state.frame_request().deadline, deadline);
            assert!(commands.drain().is_empty());
        }
    }

    #[test]
    fn system_delay_changes_reuse_hover_and_measurement_but_keep_explicit_overrides() {
        let fonts = FontContext::new(FontMgr::new());
        let started = Instant::now();
        let commands = PopupCommandQueue::new();
        let independent = PopupCommandQueue::new();
        independent.set_tooltip_delay(Duration::from_millis(700));

        for appearance in [Appearance::Dark, Appearance::Light] {
            for (style, fixed) in [
                (appearance.tooltip_style(), None),
                (appearance.tooltip_style().for_icon(), Some(Duration::ZERO)),
                (
                    {
                        let mut style = appearance.tooltip_style();
                        style.delay = TooltipDelay::Fixed(Duration::from_millis(30));
                        style
                    },
                    Some(Duration::from_millis(30)),
                ),
            ] {
                commands.set_tooltip_delay(Duration::from_millis(500));
                let mut state = State::new("fixture.help", style.clone(), &commands.producer());
                state.measure(&fonts);
                state.hovered = true;
                state.start_hover(started);
                let measured = state.measurement.as_deref().unwrap() as *const _;

                for system_ms in [500, 900, 100] {
                    commands.set_tooltip_delay(Duration::from_millis(system_ms));
                    let delay = fixed.unwrap_or(Duration::from_millis(system_ms));
                    assert_eq!(state.frame_request().deadline, Some(started + delay));
                    assert_eq!(state.hover_started_at, Some(started));
                    state.measure(&fonts);

                    assert_eq!(
                        state.measurement.as_deref().unwrap() as *const _,
                        measured,
                        "changing system timing must not reshape unchanged help"
                    );
                }

                let mut other = State::new("fixture.help", style, &independent.producer());
                other.measure(&fonts);
                other.hovered = true;
                other.start_hover(started);

                assert_eq!(
                    other.frame_request().deadline,
                    Some(started + fixed.unwrap_or(Duration::from_millis(700)))
                );

                state.handle_event(Event::CursorLeft);
                assert_eq!(state.frame_request(), FrameRequest::default());
                other.popup_visible = true;
                assert_eq!(other.frame_request(), FrameRequest::default());
            }
        }
    }

    #[test]
    fn an_unrepresentable_explicit_delay_does_not_panic_or_rearm_idle_work() {
        let commands = PopupCommandQueue::new();
        let mut style = Appearance::Dark.tooltip_style();
        style.delay = TooltipDelay::Fixed(Duration::MAX);
        let mut state = State::new("fixture.help", style, &commands.producer());
        state.popup_size = (TARGET_WIDTH, TARGET_HEIGHT);
        state.hovered = true;
        state.start_hover(Instant::now());
        assert_eq!(state.frame_request(), FrameRequest::default());
    }

    #[test]
    fn empty_or_unmeasured_help_keeps_an_elapsed_hover_idle() {
        let fonts = FontContext::new(FontMgr::new());
        let commands = PopupCommandQueue::new();
        let now = Instant::now();
        let started = now - ELAPSED_HOVER;

        for appearance in [Appearance::Dark, Appearance::Light] {
            for delay in [TooltipDelay::Fixed(Duration::ZERO), TooltipDelay::System] {
                for text in ["", "fixture.help"] {
                    let mut style = appearance.tooltip_style();
                    style.delay = delay;
                    let mut state = State::new(text, style, &commands.producer());
                    state.rect = Rect::from_wh(TARGET_WIDTH, TARGET_HEIGHT);
                    state.handle_event(Event::PointerPosition {
                        position: state.rect.center(),
                    });
                    state.start_hover(started);

                    assert_eq!(state.frame_request(), FrameRequest::default());
                    state.measure(&fonts);
                    let expected =
                        FrameRequest::deadline((!text.is_empty()).then_some(
                            started + delay.resolve(commands.producer().tooltip_delay()),
                        ));
                    assert_eq!(state.frame_request(), expected);
                    assert_eq!(state.frame_request(), expected);
                }
            }
        }

        assert!(commands.drain().is_empty());
    }

    #[test]
    fn changing_hovered_help_waits_for_measurement_and_rearms_after_leaving() {
        let fonts = FontContext::new(FontMgr::new());
        let commands = PopupCommandQueue::new();
        let started = Instant::now() - ELAPSED_HOVER;

        for appearance in [Appearance::Dark, Appearance::Light] {
            let style = appearance.tooltip_style();
            let delay = commands.producer().tooltip_delay();
            let mut state = State::new("fixture.initial", style, &commands.producer());
            state.rect = Rect::from_wh(TARGET_WIDTH, TARGET_HEIGHT);
            let pointer = Event::PointerPosition {
                position: state.rect.center(),
            };
            state.handle_event(pointer.clone());
            state.start_hover(started);
            state.measure(&fonts);

            assert_eq!(
                state.frame_request(),
                FrameRequest::deadline(Some(started + delay))
            );

            state.set_text("");
            assert_eq!(state.frame_request(), FrameRequest::default());
            state.measure(&fonts);
            assert_eq!(state.frame_request(), FrameRequest::default());

            state.set_text("fixture.replacement");
            assert_eq!(state.frame_request(), FrameRequest::default());
            state.measure(&fonts);

            assert_eq!(
                state.frame_request(),
                FrameRequest::deadline(Some(started + delay))
            );

            state.handle_event(Event::CursorLeft);
            assert_eq!(state.frame_request(), FrameRequest::default());

            let before = Instant::now();
            state.handle_event(pointer);
            let deadline = state.frame_request().deadline.unwrap();
            assert!(deadline >= before + delay && deadline <= Instant::now() + delay);
            state.handle_event(Event::Focused(false));
            assert_eq!(state.frame_request(), FrameRequest::default());
        }
    }

    #[test]
    fn help_measurement_tracks_text_style_and_font_resources() {
        let commands = PopupCommandQueue::new();
        let fonts = FontContext::new(FontMgr::new());
        let other_fonts = FontContext::new(FontMgr::new());

        let mut state = State::new(
            "fixture",
            Appearance::Dark.tooltip_style(),
            &commands.producer(),
        );

        state.measure(&fonts);
        let initial = state.popup_size;
        state.measure(&fonts);
        assert_eq!(state.popup_size, initial);
        state.set_text("fixture: a substantially longer action description");
        state.measure(&fonts);
        assert!(state.popup_size.0 > initial.0);
        let before_style = state.popup_size;
        state.style.font_size *= 2.0;
        state.measure(&fonts);
        assert!(state.popup_size.1 > before_style.1);
        state.measure(&other_fonts);

        assert!(
            state
                .measurement
                .as_deref()
                .unwrap()
                .0
                .matches(&other_fonts)
        );
    }
}
