use std::time::Instant;

use accesskit::{ActionRequest, NodeId};
use skia_safe::{Canvas, FontMgr, Rect};
use winit::window::CursorIcon;

use crate::{AccessibilityBuilder, GuiResult, ImeCursorArea, theme};

use super::{
    Card, Column, Flexible, ScrollPanel, Widget, WidgetEvent, WidgetMeasure, WidgetUpdate,
};

pub struct DialogScaffold<Message> {
    root: Column<Message>,
}

impl<Message: 'static> DialogScaffold<Message> {
    pub fn new(
        content: impl Widget<Message> + 'static,
        footer: impl Widget<Message> + 'static,
    ) -> Self {
        Self {
            root: Column::new()
                .push(
                    Flexible::new(ScrollPanel::new(theme::dialog_scroll_style(), content))
                        .grow(1.0)
                        .shrink(1.0)
                        .min_height(0.0),
                )
                .push(dialog_footer(footer)),
        }
    }
}

pub fn dialog_footer<Message>(content: impl Widget<Message> + 'static) -> Card<Message> {
    Card::with_style(content, theme::dialog_footer_style())
}

impl<Message> Widget<Message> for DialogScaffold<Message> {
    fn handle_event(&mut self, event: WidgetEvent<'_>) -> WidgetUpdate<Message> {
        self.root.handle_event(event)
    }

    fn flex_properties(&self) -> super::FlexProperties {
        self.root.flex_properties()
    }

    fn append_accessibility(
        &self,
        builder: &mut AccessibilityBuilder,
        path: &mut Vec<usize>,
        nodes: &mut Vec<NodeId>,
    ) {
        self.root.append_accessibility(builder, path, nodes);
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> WidgetUpdate<Message> {
        self.root.handle_accessibility_action(path, request)
    }

    fn has_focus(&self) -> bool {
        self.root.has_focus()
    }

    fn clear_focus(&mut self) -> bool {
        self.root.clear_focus()
    }

    fn focus_first(&mut self) -> bool {
        self.root.focus_first()
    }

    fn focus_last(&mut self) -> bool {
        self.root.focus_last()
    }

    fn advance_focus_within(&mut self, backwards: bool) -> bool {
        self.root.advance_focus_within(backwards)
    }

    fn next_frame_at(&self) -> Option<Instant> {
        self.root.next_frame_at()
    }

    fn measure(
        &mut self,
        font_manager: &FontMgr,
        available_width: f32,
    ) -> GuiResult<WidgetMeasure> {
        self.root.measure(font_manager, available_width)
    }

    fn layout(&mut self, font_manager: &FontMgr, rect: Rect) -> GuiResult<()> {
        self.root.layout(font_manager, rect)
    }

    fn draw(
        &mut self,
        canvas: &Canvas,
        font_manager: &FontMgr,
        caret_visible: bool,
    ) -> GuiResult<()> {
        self.root.draw(canvas, font_manager, caret_visible)
    }

    fn ime_allowed(&self) -> bool {
        self.root.ime_allowed()
    }

    fn ime_cursor_area(&self) -> Option<ImeCursorArea> {
        self.root.ime_cursor_area()
    }

    fn focused_rect(&self) -> Option<Rect> {
        self.root.focused_rect()
    }

    fn cursor_icon(&self) -> CursorIcon {
        self.root.cursor_icon()
    }
}
