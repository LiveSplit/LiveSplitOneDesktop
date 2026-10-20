//! Tooltip hover state, popup requests, geometry and deadlines shared by controls.
//!
//! This owns no child widget or application policy. Callers forward owner-local
//! events, measure text after content changes, and keep the weak popup producer
//! on its originating UI thread. Native owner handles are borrowed per request.

use crate::{
    FontContext, FrameRequest, PopupCommandProducer, diagnostics,
    platform::popup::popup_owner,
    popup_runtime::{PopupSourceId, PopupWindow},
    widgets::{
        Event, TooltipStyle,
        tooltip::{
            TooltipPopupRequest,
            geometry::{self, Geometry},
        },
    },
    window_surface_screen_position,
};
use skia_safe::{Point, Rect};
use std::time::Instant;
use winit::window::Window;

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
    popups: PopupCommandProducer,
    // One bounded allocation when help is first measured or its content changes;
    // keeping the cache indirect avoids inflating every wrapper/container variant.
    measurement: Option<Box<(FontContext, TooltipStyle)>>,
}

impl State {
    pub(crate) fn new(
        text: impl Into<String>,
        style: TooltipStyle,
        popups: &PopupCommandProducer,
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

    fn popup_request(&self, window: &dyn Window) -> Option<TooltipPopupRequest> {
        if !self.has_measured_text() {
            return None;
        }

        let geometry = Geometry::below(
            self.rect,
            self.popup_size,
            &self.style,
            window_surface_screen_position(window),
            window.scale_factor(),
        );
        Some(TooltipPopupRequest::new(
            self.text.clone(),
            self.style.clone(),
            geometry,
            popup_owner(window),
        ))
    }

    fn open_tooltip(&mut self, window: &dyn Window) -> bool {
        let Some(request) = self.popup_request(window) else {
            self.popup_visible = false;
            return false;
        };

        if let Err(error) = self.popups.request_popup_open(PopupWindow::tooltip(
            self.popup_source_id.clone(),
            window.id(),
            request,
        )) {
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
        if self.text == text {
            return false;
        }

        self.close_tooltip();
        self.text.clear();
        self.text.push_str(text);
        self.popup_size = (0.0, 0.0);
        self.measurement = None;
        true
    }

    pub(crate) fn start_hover(&mut self, now: Instant) {
        self.hover_started_at = Some(now);
    }

    pub(crate) fn handle_event(&mut self, event: Event<'_>) -> bool {
        let mut changed = false;
        match event {
            Event::Focused(false) | Event::CursorLeft => {
                self.hovered = false;
                self.hover_started_at = None;
                changed |= self.close_tooltip();
            }
            Event::PointerPosition { position } => {
                let hovered = point_in_rect(self.rect, position);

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
                self.hovered = point_in_rect(self.rect, position);

                if self.hovered {
                    if !was_hovered {
                        self.start_hover(Instant::now());
                    }

                    if self.style.delay.is_zero() && !self.popup_visible {
                        changed |= self.open_tooltip(window);
                    }
                } else if was_hovered {
                    self.hover_started_at = None;
                    changed |= self.close_tooltip();
                }
            }
            Event::Frame { now, window } => {
                if self.hovered
                    && !self.popup_visible
                    && self.hover_started_at.is_some_and(|started_at| {
                        now.duration_since(started_at) >= self.style.delay
                    })
                {
                    changed |= self.open_tooltip(window);
                }
            }

            Event::MouseInput { .. }
            | Event::KeyboardInput(_)
            | Event::ContextMenu { .. }
            | Event::Ime(_)
            | Event::ModifiersChanged(_)
            | Event::MouseWheel(_) => {
                if !self.hovered {
                    self.hover_started_at = None;
                    changed |= self.close_tooltip();
                }
            }
            Event::Focused(true) | Event::PopupResult(_) => {}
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
                self.hover_started_at
                    .map(|started_at| started_at + self.style.delay)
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
                cached_fonts.shares_resources(fonts) && style == &self.style
            })
        {
            return;
        }
        self.popup_size = geometry::measure(fonts, &self.text, &self.style);
        self.measurement = Some(Box::new((fonts.clone(), self.style.clone())));
    }
}

fn point_in_rect(rect: Rect, point: Point) -> bool {
    point.x >= rect.left && point.x <= rect.right && point.y >= rect.top && point.y <= rect.bottom
}

#[cfg(test)]
mod tests {
    //! Cache invalidation and idle scheduling use explicit text, style and font
    //! owners. CPU shaping and supplied hover instants need no native windows.

    use crate::{PopupCommandQueue, theme::Appearance, widgets::tooltip::state::*};
    use skia_safe::FontMgr;
    use std::time::Duration;

    // A past hover deadline reproduces immediate event-loop rearming without
    // sleeping or needing a native Frame event.
    const ELAPSED_HOVER: Duration = Duration::from_secs(1);
    // Logical-pixel bounds provide an interior pointer target without native layout.
    const TARGET_WIDTH: f32 = 40.0;
    const TARGET_HEIGHT: f32 = 20.0;

    #[test]
    fn empty_or_unmeasured_help_keeps_an_elapsed_hover_idle() {
        let fonts = FontContext::new(FontMgr::new());
        let commands = PopupCommandQueue::new();
        let now = Instant::now();
        let started = now - ELAPSED_HOVER;

        for appearance in [Appearance::Dark, Appearance::Light] {
            for delay in [Duration::ZERO, appearance.tooltip_style().delay] {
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
                        FrameRequest::deadline((!text.is_empty()).then_some(started + delay));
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
            let delay = style.delay;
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
                .shares_resources(&other_fonts)
        );
    }
}
