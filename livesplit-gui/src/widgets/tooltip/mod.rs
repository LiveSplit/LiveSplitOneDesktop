//! Tooltip wrapper interaction, delay scheduling and popup request geometry.
//!
//! The runner owns native popup windows; platform/popup interprets owner handles.
//! Callers keep widget state and borrowed owner windows on the UI thread.
//! Construction captures caller-supplied styles and does not own preference policy.

pub use crate::style_model::TooltipStyle;

use crate::FrameRequest;
use std::time::{Duration, Instant};

use crate::FontContext;
use accesskit::{ActionRequest, NodeId};
use skia_safe::{Point, Rect};
use winit::{cursor::CursorIcon, dpi::PhysicalPosition, window::Window};

use crate::{
    AccessibilityBuilder, PopupCommandProducer,
    platform::popup::{PopupHandle, popup_owner},
    popup_runtime::{PopupSourceId, PopupWindow},
    window_surface_screen_position,
};

use crate::widgets::{Widget, WidgetEvent, WidgetMeasure, WidgetUpdate, text::measure_text};

#[derive(Clone)]
pub(crate) struct TooltipPopupRequest {
    pub text: String,
    pub style: TooltipStyle,
    pub logical_position: Point,
    pub screen_position: PhysicalPosition<i32>,
    pub logical_width: f64,
    pub logical_height: f64,
    pub native_owner: Option<PopupHandle>,
}

pub struct TooltipWidget<Message> {
    child: Box<dyn Widget<Message>>,
    text: String,
    style: TooltipStyle,
    rect: Rect,
    popup_size: (f32, f32),
    hovered: bool,
    popup_visible: bool,
    hover_started_at: Option<Instant>,
    popup_source_id: PopupSourceId,
    // Supplied by the originating consumer; no ambient queue or strong owner.
    popups: PopupCommandProducer,
}

impl<Message> TooltipWidget<Message> {
    /// Captures supplied paint and timing data and owns the child through one box.
    /// Caller text conversion runs after boxing and before source identity allocation.
    /// Retains only a weak clone of the supplied UI-thread popup producer.
    pub fn new_with_style<W>(
        child: W,
        text: impl Into<String>,
        style: TooltipStyle,
        popups: &PopupCommandProducer,
    ) -> Self
    where
        W: Widget<Message> + 'static,
    {
        Self {
            child: Box::new(child),
            text: text.into(),
            style,
            rect: Rect::new_empty(),
            popup_size: (0.0, 0.0),
            hovered: false,
            popup_visible: false,
            hover_started_at: None,
            popup_source_id: PopupSourceId::new(),
            popups: popups.clone(),
        }
    }

    pub fn with_style(mut self, style: TooltipStyle) -> Self {
        self.style = style;
        self
    }

    pub fn with_delay(mut self, delay: Duration) -> Self {
        self.style.delay = delay;
        self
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

    fn close_tooltip(&mut self) -> bool {
        let changed = self.popup_visible;

        if changed {
            if let Err(error) = self.popups.request_popup_close(&self.popup_source_id) {
                eprintln!("Failed to request widget tooltip close: {error}");
            }

            self.popup_visible = false;
        }
        changed
    }

    fn start_hover(&mut self, now: Instant) {
        self.hover_started_at = Some(now);
    }
}

impl<Message> Widget<Message> for TooltipWidget<Message> {
    fn handle_event(&mut self, event: WidgetEvent<'_>) -> WidgetUpdate<Message> {
        let mut update = self.child.handle_event(event.clone());

        match event {
            WidgetEvent::Focused(false) | WidgetEvent::CursorLeft => {
                self.hovered = false;
                self.hover_started_at = None;
                update.needs_redraw |= self.close_tooltip();
            }
            WidgetEvent::PointerPosition { position } => {
                let hovered = point_in_rect(self.rect, position);

                if hovered && !self.hovered {
                    self.start_hover(Instant::now());
                } else if !hovered {
                    self.hover_started_at = None;
                    update.needs_redraw |= self.close_tooltip();
                }

                self.hovered = hovered;
            }
            WidgetEvent::CursorMoved { position, window } => {
                let was_hovered = self.hovered;
                self.hovered = point_in_rect(self.rect, position);

                if self.hovered {
                    if !was_hovered {
                        self.start_hover(Instant::now());
                    }

                    if self.style.delay.is_zero() && !self.popup_visible {
                        update.needs_redraw |= self.open_tooltip(window);
                    }
                } else if was_hovered {
                    self.hover_started_at = None;
                    update.needs_redraw |= self.close_tooltip();
                }
            }
            WidgetEvent::Frame { now, window } => {
                if self.hovered
                    && !self.popup_visible
                    && self.hover_started_at.is_some_and(|started_at| {
                        now.duration_since(started_at) >= self.style.delay
                    })
                {
                    update.needs_redraw |= self.open_tooltip(window);
                }
            }

            WidgetEvent::MouseInput { .. }
            | WidgetEvent::KeyboardInput(_)
            | WidgetEvent::ContextMenu { .. }
            | WidgetEvent::Ime(_)
            | WidgetEvent::ModifiersChanged(_)
            | WidgetEvent::MouseWheel(_) => {
                if !self.hovered {
                    self.hover_started_at = None;
                    update.needs_redraw |= self.close_tooltip();
                }
            }
            WidgetEvent::Focused(true) | WidgetEvent::PopupResult(_) => {}
        }

        update
    }

    fn append_accessibility(
        &self,
        builder: &mut AccessibilityBuilder,
        path: &mut Vec<usize>,
        nodes: &mut Vec<NodeId>,
    ) {
        self.child.append_accessibility(builder, path, nodes);
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> WidgetUpdate<Message> {
        self.child.handle_accessibility_action(path, request)
    }

    fn has_focus(&self) -> bool {
        self.child.has_focus()
    }

    fn clear_focus(&mut self) -> bool {
        self.child.clear_focus()
    }

    fn focus_first(&mut self) -> bool {
        self.child.focus_first()
    }

    fn focus_last(&mut self) -> bool {
        self.child.focus_last()
    }

    fn advance_focus_within(&mut self, backwards: bool) -> bool {
        self.child.advance_focus_within(backwards)
    }

    fn should_dispatch_tab_to_focused_child(&self, backwards: bool) -> bool {
        self.child.should_dispatch_tab_to_focused_child(backwards)
    }

    fn frame_request(&self) -> FrameRequest {
        self.child.frame_request().merge(FrameRequest::deadline(
            if self.hovered && !self.popup_visible {
                self.hover_started_at
                    .map(|started_at| started_at + self.style.delay)
            } else {
                None
            },
        ))
    }

    fn measure(
        &mut self,
        fonts: &FontContext,
        available_width: f32,
    ) -> crate::GuiResult<WidgetMeasure> {
        let child = self.child.measure(fonts, available_width)?;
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
        Ok(child)
    }

    fn layout(&mut self, fonts: &FontContext, rect: Rect) -> crate::GuiResult<()> {
        self.rect = rect;
        self.child.layout(fonts, rect)
    }

    fn draw(
        &mut self,
        canvas: &skia_safe::Canvas,
        fonts: &FontContext,
        caret_visible: bool,
    ) -> crate::GuiResult<()> {
        self.child.draw(canvas, fonts, caret_visible)
    }

    fn ime_allowed(&self) -> bool {
        self.child.ime_allowed()
    }

    fn ime_cursor_area(&self) -> Option<crate::ImeCursorArea> {
        self.child.ime_cursor_area()
    }

    fn focused_rect(&self) -> Option<Rect> {
        self.child.focused_rect()
    }

    fn cursor_icon(&self) -> CursorIcon {
        self.child.cursor_icon()
    }
}

fn point_in_rect(rect: Rect, point: Point) -> bool {
    point.x >= rect.left && point.x <= rect.right && point.y >= rect.top && point.y <= rect.bottom
}

#[cfg(test)]
mod tests;
