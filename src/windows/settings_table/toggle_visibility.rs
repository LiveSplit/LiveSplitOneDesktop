//! Child-widget visibility selected by an explicit toggle value.
//!
//! The embedding row applies settings; this wrapper owns only conditional widget
//! forwarding. Keep the child and shared toggle handle on the UI thread and use
//! the caller's font resources for measurement and drawing.

use super::*;
use livesplit_gui::FrameRequest;

pub(in crate::windows) struct ToggleVisibility<Message> {
    visible: ToggleHandle,
    child: Box<dyn Widget<Message>>,
    visible_value: bool,
}

impl<Message> ToggleVisibility<Message> {
    pub(in crate::windows) fn new(
        child: impl Widget<Message> + 'static,
        visible: ToggleHandle,
    ) -> Self {
        Self {
            visible,
            child: Box::new(child),
            visible_value: true,
        }
    }

    /// Show a dependent hint only when the control differs from its active value.
    pub(in crate::windows) fn when_value(mut self, value: bool) -> Self {
        self.visible_value = value;
        self
    }

    fn is_visible(&self) -> bool {
        self.visible.get() == self.visible_value
    }
}

impl<Message> Widget<Message> for ToggleVisibility<Message> {
    fn handle_event(&mut self, event: WidgetEvent<'_>) -> WidgetUpdate<Message> {
        if self.is_visible() {
            self.child.handle_event(event)
        } else {
            let _ = self.child.clear_focus();
            WidgetUpdate::none()
        }
    }

    fn flex_properties(&self) -> livesplit_gui::widgets::FlexProperties {
        if self.is_visible() {
            self.child.flex_properties()
        } else {
            livesplit_gui::widgets::FlexProperties::default()
        }
    }

    fn append_accessibility(
        &self,
        builder: &mut AccessibilityBuilder,
        path: &mut Vec<usize>,
        nodes: &mut Vec<livesplit_gui::accesskit::NodeId>,
    ) {
        if self.is_visible() {
            self.child.append_accessibility(builder, path, nodes);
        }
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> WidgetUpdate<Message> {
        if self.is_visible() {
            self.child.handle_accessibility_action(path, request)
        } else {
            WidgetUpdate::none()
        }
    }

    fn has_focus(&self) -> bool {
        self.is_visible() && self.child.has_focus()
    }

    fn clear_focus(&mut self) -> bool {
        self.child.clear_focus()
    }

    fn focus_first(&mut self) -> bool {
        self.is_visible() && self.child.focus_first()
    }

    fn focus_last(&mut self) -> bool {
        self.is_visible() && self.child.focus_last()
    }

    fn advance_focus_within(&mut self, backwards: bool) -> bool {
        self.is_visible() && self.child.advance_focus_within(backwards)
    }

    fn frame_request(&self) -> FrameRequest {
        if self.is_visible() {
            self.child.frame_request()
        } else {
            FrameRequest::default()
        }
    }

    fn measure(
        &mut self,
        fonts: &FontContext,
        available_width: f32,
    ) -> GuiResult<livesplit_gui::widgets::WidgetMeasure> {
        if self.is_visible() {
            self.child.measure(fonts, available_width)
        } else {
            Ok(Default::default())
        }
    }

    fn layout(&mut self, fonts: &FontContext, rect: Rect) -> GuiResult<()> {
        if self.is_visible() {
            self.child.layout(fonts, rect)
        } else {
            self.child.layout(fonts, Rect::new_empty())
        }
    }

    fn draw(&mut self, canvas: &Canvas, fonts: &FontContext, caret_visible: bool) -> GuiResult<()> {
        if self.is_visible() {
            self.child.draw(canvas, fonts, caret_visible)
        } else {
            Ok(())
        }
    }

    fn ime_allowed(&self) -> bool {
        self.is_visible() && self.child.ime_allowed()
    }

    fn ime_cursor_area(&self) -> Option<livesplit_gui::ImeCursorArea> {
        self.is_visible()
            .then(|| self.child.ime_cursor_area())
            .flatten()
    }

    fn focused_rect(&self) -> Option<Rect> {
        self.is_visible()
            .then(|| self.child.focused_rect())
            .flatten()
    }

    fn cursor_icon(&self) -> CursorIcon {
        if self.is_visible() {
            self.child.cursor_icon()
        } else {
            CursorIcon::Default
        }
    }
}
