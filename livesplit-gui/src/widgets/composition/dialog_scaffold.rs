//! Scrollable dialog-body and footer composition with widget keyboard routing.
//!
//! Callers supply localized content and captured styles, and handle emitted messages.
//! Native dialog ownership and close policy remain with the runtime/application.
//! Keep children and replacement handles on the UI thread and borrow caller-owned fonts.

use crate::{
    AccessibilityBuilder, EditingContext, FontContext, FrameRequest, GuiResult, ImeCursorArea,
    graphics::{Canvas, Point, Rect},
    interaction::events::{CursorIcon, ElementState, Key, NamedKey},
    widgets::{
        Card, CardStyle, Column, Event, FlexProperties, Flexible, Measure, PanelStyle, ScrollPanel,
        Slot, SlotHandle, TabStart, Update, Widget,
    },
};
use accesskit::{ActionRequest, NodeId};

pub struct DialogScaffold<Message> {
    footer: SlotHandle<Message>,
    root: Column<Message>,
}

impl<Message: 'static> DialogScaffold<Message> {
    /// Retains the supplied body/footer styles with the widget tree. Selecting or
    /// refreshing appearance belongs to the caller, so composing a dialog cannot
    /// accidentally observe a different application's preference.
    pub fn new(
        content: impl Widget<Message> + 'static,
        footer: impl Widget<Message> + 'static,
        scroll_style: PanelStyle,
        footer_style: CardStyle,
    ) -> Self {
        let footer = SlotHandle::new(footer);
        Self {
            footer: footer.clone(),
            root: Column::with_scroll_body(
                Flexible::new(ScrollPanel::new(scroll_style, content))
                    .grow(1.0)
                    .shrink(1.0)
                    .min_height(0.0),
            )
            .push(dialog_footer(Slot::new(footer), footer_style)),
        }
    }

    pub fn footer_has_focus(&self) -> bool {
        self.footer.has_focus()
    }
}

/// Wraps footer content in caller-supplied chrome without selecting a palette.
pub fn dialog_footer<Message>(
    content: impl Widget<Message> + 'static,
    style: CardStyle,
) -> Card<Message> {
    Card::with_style(content, style)
}

impl<Message> Widget<Message> for DialogScaffold<Message> {
    fn handle_event(&mut self, event: Event<'_>) -> Update<Message> {
        if let Event::KeyboardInput(key_event) = &event
            && key_event.state == ElementState::Pressed
            && self.footer.has_focus()
        {
            let backwards = match key_event.logical_key.as_ref() {
                Key::Named(NamedKey::ArrowLeft) => Some(true),
                Key::Named(NamedKey::ArrowRight) => Some(false),
                _ => None,
            };
            if let Some(backwards) = backwards {
                let mut update = self.footer.handle_event(event);
                if !update.owns_key() {
                    update.needs_redraw |= self.footer.advance_focus_within(backwards)
                        || if backwards {
                            self.footer.focus_last()
                        } else {
                            self.footer.focus_first()
                        };
                }
                return update.handled_key();
            }
        }

        self.root.handle_event(event)
    }

    fn flex_properties(&self) -> FlexProperties {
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
    ) -> Update<Message> {
        self.root.handle_accessibility_action(path, request)
    }

    fn set_viewport(&mut self, viewport: Rect) {
        self.root.set_viewport(viewport);
    }

    fn captures_pointer(&self) -> bool {
        self.root.captures_pointer()
    }

    fn tab_start(&self) -> Option<TabStart> {
        self.root.tab_start()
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

    fn should_dispatch_tab_to_focused_child(&self, backwards: bool) -> bool {
        self.root.should_dispatch_tab_to_focused_child(backwards)
    }

    fn frame_request(&self) -> FrameRequest {
        self.root.frame_request()
    }

    fn measure(&mut self, fonts: &FontContext, available_width: f32) -> GuiResult<Measure> {
        self.root.measure(fonts, available_width)
    }

    fn layout(&mut self, fonts: &FontContext, rect: Rect) -> GuiResult<()> {
        self.root.layout(fonts, rect)
    }

    fn draw(&mut self, canvas: &Canvas, fonts: &FontContext, caret_visible: bool) -> GuiResult<()> {
        self.root.draw(canvas, fonts, caret_visible)
    }

    fn ime_allowed(&self) -> bool {
        self.root.ime_allowed()
    }

    fn ime_cursor_area(&self) -> Option<ImeCursorArea> {
        self.root.ime_cursor_area()
    }

    fn contains_focused_text(&self, position: Point) -> bool {
        self.root.contains_focused_text(position)
    }

    fn editing(&self) -> Option<EditingContext> {
        self.root.editing()
    }

    fn focused_rect(&self) -> Option<Rect> {
        self.root.focused_rect()
    }

    fn cursor_icon(&self) -> CursorIcon {
        self.root.cursor_icon()
    }
}
