//! Tooltip hover state, popup requests, geometry and deadlines shared by controls.
//!
//! This owns no child widget or application policy. Callers forward owner-local
//! events, measure text after content changes, and keep the weak popup producer
//! on its originating UI thread. Native owner handles are borrowed per request.

use crate::{
    FontContext, FrameRequest, PopupCommandProducer,
    platform::popup::popup_owner,
    popup_runtime::{PopupSourceId, PopupWindow},
    widgets::{Event, TooltipStyle, text::measure_text, tooltip::TooltipPopupRequest},
    window_surface_screen_position,
};
use skia_safe::{Point, Rect};
use std::time::Instant;
use winit::{dpi::PhysicalPosition, window::Window};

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

    fn popup_request(&self, window: &dyn Window) -> Option<TooltipPopupRequest> {
        if self.text.is_empty() || self.popup_size.0 <= 0.0 || self.popup_size.1 <= 0.0 {
            return None;
        }

        let inner_position = window_surface_screen_position(window);
        let scale_factor = window.scale_factor();
        let logical_position = Point::new(
            (self.rect.left + (self.rect.width() - self.popup_size.0) * 0.5).max(0.0),
            (self.rect.bottom + self.style.offset_y).max(0.0),
        );

        Some(TooltipPopupRequest {
            text: self.text.clone(),
            style: self.style.clone(),
            logical_position,
            screen_position: PhysicalPosition::new(
                inner_position.x + (logical_position.x as f64 * scale_factor).round() as i32,
                inner_position.y + (logical_position.y as f64 * scale_factor).round() as i32,
            ),
            logical_width: self.popup_size.0 as f64,
            logical_height: self.popup_size.1 as f64,
            native_owner: popup_owner(window),
        })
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
            eprintln!("Failed to request widget tooltip: {error}");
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
                eprintln!("Failed to request widget tooltip close: {error}");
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
        FrameRequest::deadline(if self.hovered && !self.popup_visible {
            self.hover_started_at
                .map(|started_at| started_at + self.style.delay)
        } else {
            None
        })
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
        let max_text_width = (self.style.max_width - self.style.padding_x * 2.0).max(1.0);
        let text = measure_text(
            fonts,
            &self.text,
            self.style.font_size,
            self.style.font_families,
            max_text_width,
            false,
            false,
        );
        self.popup_size = (
            (text.width + self.style.padding_x * 2.0).min(self.style.max_width.max(1.0)),
            text.height + self.style.padding_y * 2.0,
        );
        self.measurement = Some(Box::new((fonts.clone(), self.style.clone())));
    }
}

fn point_in_rect(rect: Rect, point: Point) -> bool {
    point.x >= rect.left && point.x <= rect.right && point.y >= rect.top && point.y <= rect.bottom
}

#[cfg(test)]
mod tests {
    //! Cache invalidation uses explicit text, style and immutable font owners.
    //! These tests need only CPU font shaping, never popup windows or a clock.

    use crate::{PopupCommandQueue, theme::Appearance, widgets::tooltip::state::*};
    use skia_safe::FontMgr;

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
