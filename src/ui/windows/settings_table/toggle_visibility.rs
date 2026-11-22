//! Child-widget visibility selected by an explicit toggle value.
//!
//! The embedding row applies settings; this wrapper owns only conditional widget
//! forwarding. Keep the child and shared toggle handle on the UI thread and use
//! the caller's font resources for measurement and drawing.

use crate::ui::windows::settings_table::*;
use livesplit_gui::{
    EditingContext, FrameRequest,
    accesskit::NodeId,
    graphics::Point,
    widgets::{FlexProperties, Measure},
};

pub struct ToggleVisibility<Message> {
    visible: ToggleHandle,
    child: Box<dyn Widget<Message>>,
    visible_value: bool,
}

impl<Message> ToggleVisibility<Message> {
    pub fn new(child: impl Widget<Message> + 'static, visible: ToggleHandle) -> Self {
        Self {
            visible,
            child: Box::new(child),
            visible_value: true,
        }
    }

    /// Show a dependent hint only when the control differs from its active value.
    pub fn when_value(mut self, value: bool) -> Self {
        self.visible_value = value;
        self
    }

    fn is_visible(&self) -> bool {
        self.visible.get() == self.visible_value
    }
}

impl<Message> Widget<Message> for ToggleVisibility<Message> {
    fn handle_event(&mut self, event: Event<'_>) -> Update<Message> {
        if self.is_visible() {
            self.child.handle_event(event)
        } else {
            // The enclosing visibility change already redraws after clearing hidden focus.
            let _ = self.child.clear_focus();
            Update::none()
        }
    }

    fn flex_properties(&self) -> FlexProperties {
        if self.is_visible() {
            self.child.flex_properties()
        } else {
            FlexProperties::default()
        }
    }

    fn append_accessibility(
        &self,
        builder: &mut AccessibilityBuilder,
        path: &mut Vec<usize>,
        nodes: &mut Vec<NodeId>,
    ) {
        if self.is_visible() {
            self.child.append_accessibility(builder, path, nodes);
        }
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> Update<Message> {
        if self.is_visible() {
            self.child.handle_accessibility_action(path, request)
        } else {
            Update::none()
        }
    }

    fn set_viewport(&mut self, viewport: Rect) {
        let visible = if self.is_visible() {
            viewport
        } else {
            Rect::new_empty()
        };
        self.child.set_viewport(visible);
    }

    fn captures_pointer(&self) -> bool {
        self.is_visible() && self.child.captures_pointer()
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

    fn measure(&mut self, fonts: &FontContext, available_width: f32) -> GuiResult<Measure> {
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

    fn contains_focused_text(&self, position: Point) -> bool {
        self.is_visible() && self.child.contains_focused_text(position)
    }

    fn editing(&self) -> Option<EditingContext> {
        self.is_visible().then(|| self.child.editing()).flatten()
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
