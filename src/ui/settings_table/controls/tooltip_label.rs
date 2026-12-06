//! Common widget forwarding for plain settings labels and labels with tooltips.
//!
//! Row builders select content and localized text; the toolkit owns tooltip
//! behavior. Both variants borrow caller fonts and stay on the UI thread.

use livesplit_gui::{
    AccessibilityBuilder, EditingContext, FontContext, FrameRequest, GuiResult,
    accesskit::{ActionRequest, NodeId},
    graphics::{Canvas, Point, Rect},
    input::CursorIcon,
    widgets::{Align, Event, FlexProperties, Measure, TabStart, Tooltip, Update, Widget},
};

pub enum TooltipLabel<Message> {
    Plain(Align<Message>),
    WithTooltip(Tooltip<Message>),
}

impl<Message> Widget<Message> for TooltipLabel<Message> {
    fn handle_event(&mut self, event: Event<'_>) -> Update<Message> {
        match self {
            Self::Plain(widget) => widget.handle_event(event),
            Self::WithTooltip(widget) => widget.handle_event(event),
        }
    }

    fn flex_properties(&self) -> FlexProperties {
        match self {
            Self::Plain(widget) => widget.flex_properties(),
            Self::WithTooltip(widget) => widget.flex_properties(),
        }
    }

    fn append_accessibility(
        &self,
        builder: &mut AccessibilityBuilder,
        path: &mut Vec<usize>,
        nodes: &mut Vec<NodeId>,
    ) {
        match self {
            Self::Plain(widget) => widget.append_accessibility(builder, path, nodes),
            Self::WithTooltip(widget) => widget.append_accessibility(builder, path, nodes),
        }
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> Update<Message> {
        match self {
            Self::Plain(widget) => widget.handle_accessibility_action(path, request),
            Self::WithTooltip(widget) => widget.handle_accessibility_action(path, request),
        }
    }

    fn set_viewport(&mut self, viewport: Rect) {
        match self {
            Self::Plain(widget) => widget.set_viewport(viewport),
            Self::WithTooltip(widget) => widget.set_viewport(viewport),
        }
    }

    fn captures_pointer(&self) -> bool {
        match self {
            Self::Plain(widget) => widget.captures_pointer(),
            Self::WithTooltip(widget) => widget.captures_pointer(),
        }
    }

    fn tab_start(&self) -> Option<TabStart> {
        match self {
            Self::Plain(widget) => widget.tab_start(),
            Self::WithTooltip(widget) => widget.tab_start(),
        }
    }

    fn has_focus(&self) -> bool {
        match self {
            Self::Plain(widget) => widget.has_focus(),
            Self::WithTooltip(widget) => widget.has_focus(),
        }
    }

    fn clear_focus(&mut self) -> bool {
        match self {
            Self::Plain(widget) => widget.clear_focus(),
            Self::WithTooltip(widget) => widget.clear_focus(),
        }
    }

    fn focus_first(&mut self) -> bool {
        match self {
            Self::Plain(widget) => widget.focus_first(),
            Self::WithTooltip(widget) => widget.focus_first(),
        }
    }

    fn focus_last(&mut self) -> bool {
        match self {
            Self::Plain(widget) => widget.focus_last(),
            Self::WithTooltip(widget) => widget.focus_last(),
        }
    }

    fn advance_focus_within(&mut self, backwards: bool) -> bool {
        match self {
            Self::Plain(widget) => widget.advance_focus_within(backwards),
            Self::WithTooltip(widget) => widget.advance_focus_within(backwards),
        }
    }

    fn frame_request(&self) -> FrameRequest {
        match self {
            Self::Plain(widget) => widget.frame_request(),
            Self::WithTooltip(widget) => widget.frame_request(),
        }
    }

    fn measure(&mut self, fonts: &FontContext, available_width: f32) -> GuiResult<Measure> {
        match self {
            Self::Plain(widget) => widget.measure(fonts, available_width),
            Self::WithTooltip(widget) => widget.measure(fonts, available_width),
        }
    }

    fn layout(&mut self, fonts: &FontContext, rect: Rect) -> GuiResult<()> {
        match self {
            Self::Plain(widget) => widget.layout(fonts, rect),
            Self::WithTooltip(widget) => widget.layout(fonts, rect),
        }
    }

    fn draw(&mut self, canvas: &Canvas, fonts: &FontContext, caret_visible: bool) -> GuiResult<()> {
        match self {
            Self::Plain(widget) => widget.draw(canvas, fonts, caret_visible),
            Self::WithTooltip(widget) => widget.draw(canvas, fonts, caret_visible),
        }
    }

    fn ime_allowed(&self) -> bool {
        match self {
            Self::Plain(widget) => widget.ime_allowed(),
            Self::WithTooltip(widget) => widget.ime_allowed(),
        }
    }

    fn ime_cursor_area(&self) -> Option<livesplit_gui::ImeCursorArea> {
        match self {
            Self::Plain(widget) => widget.ime_cursor_area(),
            Self::WithTooltip(widget) => widget.ime_cursor_area(),
        }
    }

    fn contains_focused_text(&self, position: Point) -> bool {
        match self {
            Self::Plain(widget) => widget.contains_focused_text(position),
            Self::WithTooltip(widget) => widget.contains_focused_text(position),
        }
    }

    fn editing(&self) -> Option<EditingContext> {
        match self {
            Self::Plain(widget) => widget.editing(),
            Self::WithTooltip(widget) => widget.editing(),
        }
    }

    fn focused_rect(&self) -> Option<Rect> {
        match self {
            Self::Plain(widget) => widget.focused_rect(),
            Self::WithTooltip(widget) => widget.focused_rect(),
        }
    }

    fn cursor_icon(&self) -> CursorIcon {
        match self {
            Self::Plain(widget) => widget.cursor_icon(),
            Self::WithTooltip(widget) => widget.cursor_icon(),
        }
    }
}
