//! Interaction shared by the segment table's menu cells. The caller supplies
//! the content, activation policy and menu entries. Prepare the menu only on
//! invocation so localized labels and the target row reflect that opening.

use crate::ui::windows::editors::splits::shell::action::SplitsEditorAction;
use livesplit_gui::{
    AccessibilityBuilder, EditingContext, FontContext, FrameRequest, GuiResult,
    PopupCommandProducer, PopupSourceId,
    accesskit::{ActionRequest, NodeId},
    graphics::{Canvas, Point, Rect},
    input::CursorIcon,
    widgets::{Event, Measure, MenuTarget, PopupMenuHandle, Update, Widget},
};

/// The destination and logical width of a menu opened by this cell.
pub struct Popup {
    pub handle: PopupMenuHandle,
    pub source: PopupSourceId,
    pub producer: PopupCommandProducer,
    pub width: f64,
}

/// A focusable table cell with caller-owned content and event-time menu entries.
pub struct MenuCell<F> {
    target: MenuTarget,
    content: Box<dyn Widget<SplitsEditorAction>>,
    popup: Popup,
    prepare: F,
    content_alpha: u8,
    rect: Rect,
    hovered: bool,
}

impl<F: Fn(&PopupMenuHandle)> MenuCell<F> {
    pub fn new(
        target: MenuTarget,
        content: Box<dyn Widget<SplitsEditorAction>>,
        popup: Popup,
        prepare: F,
    ) -> Self {
        Self {
            target,
            content,
            popup,
            prepare,
            content_alpha: u8::MAX,
            rect: Rect::new_empty(),
            hovered: false,
        }
    }

    /// Dim inherited content while leaving the focus indicator fully opaque.
    pub fn with_content_alpha(mut self, alpha: u8) -> Self {
        self.content_alpha = alpha;
        self
    }

    /// Refresh the entries and publish the semantic target before opening the menu.
    pub fn prepare_menu(&self) {
        (self.prepare)(&self.popup.handle);
    }
}

impl<F: Fn(&PopupMenuHandle)> Widget<SplitsEditorAction> for MenuCell<F> {
    fn handle_event(&mut self, event: Event<'_>) -> Update<SplitsEditorAction> {
        let mut update = self.content.handle_event(event.clone());
        let (changed, invocation) = self.target.handle_event(&event);
        update.needs_redraw |= changed;

        if let Some(invocation) = invocation {
            self.prepare_menu();
            update.needs_redraw |= invocation.open(
                &self.popup.handle,
                self.popup.source.clone(),
                self.popup.width,
                &self.popup.producer,
            );
        }

        match event {
            Event::CursorMoved { position, .. } | Event::PointerPosition { position } => {
                let hovered = self.rect.contains_point_inclusive(position);

                if hovered != self.hovered {
                    self.hovered = hovered;
                    update.needs_redraw = true;
                }
            }
            Event::CursorLeft if self.hovered => {
                self.hovered = false;
                update.needs_redraw = true;
            }
            Event::CursorLeft => {}
            _ => {}
        }

        update
    }

    fn append_accessibility(
        &self,
        builder: &mut AccessibilityBuilder,
        path: &mut Vec<usize>,
        nodes: &mut Vec<NodeId>,
    ) {
        self.target.append_accessibility(builder, path, nodes);
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> Update<SplitsEditorAction> {
        Update::redraw_if(self.target.handle_accessibility_action(path, request))
    }

    fn has_focus(&self) -> bool {
        self.target.has_focus()
    }

    fn clear_focus(&mut self) -> bool {
        self.target.clear_focus()
    }

    fn focus_first(&mut self) -> bool {
        self.target.focus()
    }

    fn focus_last(&mut self) -> bool {
        self.target.focus()
    }

    fn advance_focus_within(&mut self, _backwards: bool) -> bool {
        self.target.clear_focus();
        false
    }

    fn frame_request(&self) -> FrameRequest {
        self.content
            .frame_request()
            .merge(self.target.frame_request())
    }

    fn measure(&mut self, fonts: &FontContext, available_width: f32) -> GuiResult<Measure> {
        self.content.measure(fonts, available_width)
    }

    fn layout(&mut self, fonts: &FontContext, rect: Rect) -> GuiResult<()> {
        self.rect = rect;
        self.target.set_bounds(rect);
        self.content.layout(fonts, rect)
    }

    fn draw(&mut self, canvas: &Canvas, fonts: &FontContext, caret_visible: bool) -> GuiResult<()> {
        if self.content_alpha == u8::MAX {
            self.content.draw(canvas, fonts, caret_visible)?;
        } else {
            let save_count = canvas.save_layer_alpha(self.rect, self.content_alpha);
            let result = self.content.draw(canvas, fonts, caret_visible);
            canvas.restore_to_count(save_count);
            result?;
        }

        self.target.draw_focus(canvas);
        Ok(())
    }

    fn ime_allowed(&self) -> bool {
        self.content.ime_allowed()
    }

    fn ime_cursor_area(&self) -> Option<livesplit_gui::ImeCursorArea> {
        self.content.ime_cursor_area()
    }

    fn contains_focused_text(&self, position: Point) -> bool {
        self.content.contains_focused_text(position)
    }

    fn editing(&self) -> Option<EditingContext> {
        self.content.editing()
    }

    fn focused_rect(&self) -> Option<Rect> {
        self.target.focused_rect()
    }

    fn cursor_icon(&self) -> CursorIcon {
        if self.hovered {
            CursorIcon::Pointer
        } else {
            self.content.cursor_icon()
        }
    }
}
