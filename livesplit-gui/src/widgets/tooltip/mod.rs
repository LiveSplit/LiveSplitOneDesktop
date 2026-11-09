//! Tooltip wrapper interaction, delay scheduling and popup request geometry.
//!
//! The runner owns native popup windows; platform/popup interprets owner handles.
//! Callers keep widget state and borrowed owner windows on the UI thread.
//! Construction captures caller-supplied styles. The injected popup producer also
//! supplies cached system timing; widgets never observe the OS or choose defaults.

pub use crate::style_model::{TooltipDelay, TooltipStyle};

use crate::{
    AccessibilityBuilder, EditingContext, FontContext, FrameRequest, PopupCommandProducer,
    graphics::{Point, Rect},
    platform::popup::PopupHandle,
    widgets::{Event, Measure, Update, Widget},
};
use accesskit::{ActionRequest, NodeId};
use std::time::Duration;
use winit::{cursor::CursorIcon, dpi::PhysicalPosition};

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

pub(crate) mod geometry;
pub(crate) mod state;
use state::State;

impl TooltipPopupRequest {
    /// Assemble identical tooltip geometry for widget and composite-menu callers.
    /// The opener supplies native ownership separately from logical placement.
    pub(crate) fn new(
        text: String,
        style: TooltipStyle,
        geometry: geometry::Geometry,
        native_owner: Option<PopupHandle>,
    ) -> Self {
        Self {
            text,
            style,
            logical_position: geometry.logical_position,
            screen_position: geometry.screen_position,
            logical_width: f64::from(geometry.size.0),
            logical_height: f64::from(geometry.size.1),
            native_owner,
        }
    }
}

pub struct Tooltip<Message> {
    child: Box<dyn Widget<Message>>,
    state: State,
}

impl<Message> Tooltip<Message> {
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
        let child = Box::new(child);
        Self {
            child,
            state: State::new(text, style, popups),
        }
    }

    pub fn with_style(mut self, style: TooltipStyle) -> Self {
        self.state.style = style;
        self
    }

    pub fn with_delay(mut self, delay: Duration) -> Self {
        self.state.style.delay = TooltipDelay::Fixed(delay);
        self
    }
}

impl<Message> Widget<Message> for Tooltip<Message> {
    fn handle_event(&mut self, event: Event<'_>) -> Update<Message> {
        let mut update = self.child.handle_event(event.clone());

        update.needs_redraw |= self.state.handle_event(event);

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
    ) -> Update<Message> {
        self.child.handle_accessibility_action(path, request)
    }

    fn set_viewport(&mut self, viewport: Rect) {
        self.child.set_viewport(viewport);
    }

    fn captures_pointer(&self) -> bool {
        self.child.captures_pointer()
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
        self.child.frame_request().merge(self.state.frame_request())
    }

    fn measure(&mut self, fonts: &FontContext, available_width: f32) -> crate::GuiResult<Measure> {
        let child = self.child.measure(fonts, available_width)?;
        self.state.measure(fonts);
        Ok(child)
    }

    fn layout(&mut self, fonts: &FontContext, rect: Rect) -> crate::GuiResult<()> {
        self.state.set_rect(rect);
        self.child.layout(fonts, rect)
    }

    fn draw(
        &mut self,
        canvas: &crate::graphics::Canvas,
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

    fn editing(&self) -> Option<EditingContext> {
        self.child.editing()
    }

    fn focused_rect(&self) -> Option<Rect> {
        self.child.focused_rect()
    }

    fn cursor_icon(&self) -> CursorIcon {
        self.child.cursor_icon()
    }
}

#[cfg(test)]
mod tests;
