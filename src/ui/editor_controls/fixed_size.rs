//! Mount a child at a fixed logical extent in an editor row.
//! Only measurement and flex sizing change. All input, focus, accessibility
//! and painting belong to the child, including its current IME geometry.

use livesplit_gui::{
    AccessibilityBuilder, EditingContext, FontContext, FrameRequest, GuiResult,
    accesskit::{ActionRequest, NodeId},
    graphics::{Canvas, Point, Rect},
    input::CursorIcon,
    widgets::{Event, FlexProperties, Measure, TabStart, Update, Widget},
};

pub struct FixedSize<Message> {
    width: f32,
    height: f32,
    measure_height: bool,
    child: Box<dyn Widget<Message>>,
}

impl<Message> FixedSize<Message> {
    pub fn new<W>(child: W, width: f32, height: f32) -> Self
    where
        W: Widget<Message> + 'static,
    {
        Self {
            width,
            height,
            measure_height: false,
            child: Box::new(child),
        }
    }

    /// Allow a fixed-width column heading to wrap without shifting the editor
    /// columns beneath it. Its original height remains the pointer target minimum.
    pub fn fit_content_height(mut self, fit: bool) -> Self {
        self.measure_height = fit;
        self
    }
}

impl<Message> Widget<Message> for FixedSize<Message> {
    fn handle_event(&mut self, event: Event<'_>) -> Update<Message> {
        self.child.handle_event(event)
    }

    fn flex_properties(&self) -> FlexProperties {
        FlexProperties {
            grow: Some(0.0),
            shrink: Some(0.0),
            min_width: Some(self.width),
            min_height: Some(self.height),
        }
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

    fn tab_start(&self) -> Option<TabStart> {
        self.child.tab_start()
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

    // A focused child can claim the Tab key before its container moves focus,
    // as a text field showing an inline completion does to accept it. Without
    // this forward the trait default (false) answers for the child, and the
    // enclosing row moves focus away instead of delivering the key.
    fn should_dispatch_tab_to_focused_child(&self, backwards: bool) -> bool {
        self.child.should_dispatch_tab_to_focused_child(backwards)
    }

    fn frame_request(&self) -> FrameRequest {
        self.child.frame_request()
    }

    fn measure(&mut self, fonts: &FontContext, _available_width: f32) -> GuiResult<Measure> {
        Ok(Measure {
            width: self.width,
            height: if self.measure_height {
                self.child
                    .measure(fonts, self.width)?
                    .height
                    .max(self.height)
            } else {
                self.height
            },
        })
    }

    fn layout(&mut self, fonts: &FontContext, rect: Rect) -> GuiResult<()> {
        self.child.layout(
            fonts,
            Rect::from_xywh(rect.left, rect.top, rect.width(), rect.height()),
        )
    }

    fn draw(&mut self, canvas: &Canvas, fonts: &FontContext, caret_visible: bool) -> GuiResult<()> {
        self.child.draw(canvas, fonts, caret_visible)
    }

    fn ime_allowed(&self) -> bool {
        self.child.ime_allowed()
    }

    fn ime_cursor_area(&self) -> Option<livesplit_gui::ImeCursorArea> {
        self.child.ime_cursor_area()
    }

    fn contains_focused_text(&self, position: Point) -> bool {
        self.child.contains_focused_text(position)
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
mod tests {
    //! Checks that the wrapper passes its child's Tab dispatch decision
    //! through unchanged, in both directions.

    use crate::ui::editor_controls::fixed_size::FixedSize;
    use livesplit_gui::widgets::{Event, Update, Widget};

    /// A composite stand-in that keeps Tab only when moving forwards, so the
    /// test can tell a forwarded answer from the trait default and from a
    /// dropped direction.
    struct KeepsForwardTab;

    impl Widget<()> for KeepsForwardTab {
        fn handle_event(&mut self, _event: Event<'_>) -> Update<()> {
            Update::none()
        }

        fn should_dispatch_tab_to_focused_child(&self, backwards: bool) -> bool {
            !backwards
        }
    }

    #[test]
    fn the_child_decides_whether_it_keeps_tab() {
        let cell = FixedSize::new(KeepsForwardTab, 96.0, 32.0);

        assert!(cell.should_dispatch_tab_to_focused_child(false));
        assert!(!cell.should_dispatch_tab_to_focused_child(true));
    }
}
