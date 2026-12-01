//! Lay out a chooser's alternative control groups at one stable size.
//! Only the chosen page takes input or exposes accessibility nodes. Retaining
//! the palette and reserving the largest page keeps the next click in place,
//! including when switching between a gradient and the taller image editor.

use livesplit_gui::{
    AccessibilityBuilder, EditingContext, FontContext, FrameRequest, GuiResult, ImeCursorArea,
    accesskit::{ActionRequest, NodeId},
    graphics::{Canvas, Point, Rect},
    input::CursorIcon,
    widgets::{Event, Measure, TabStart, Update, Widget},
};

struct Page<K: 'static, M> {
    modes: &'static [K],
    content: Box<dyn Widget<M>>,
}

pub struct Pages<K: 'static, M> {
    selection: Box<dyn Fn() -> K>,
    pages: Vec<Page<K, M>>,
}

impl<K: PartialEq + 'static, M: 'static> Pages<K, M> {
    pub fn new(selection: impl Fn() -> K + 'static) -> Self {
        Self {
            selection: Box::new(selection),
            pages: Vec::new(),
        }
    }

    /// Register one subtree for the listed modes. Sharing the color page
    /// keeps its text fields and editing state alive when the fill changes.
    pub fn push(mut self, modes: &'static [K], page: impl Widget<M> + 'static) -> Self {
        self.pages.push(Page {
            modes,
            content: Box::new(page),
        });
        self
    }

    fn selected(&self) -> Option<usize> {
        let mode = (self.selection)();
        self.pages
            .iter()
            .position(|page| page.modes.contains(&mode))
    }

    fn active(&self) -> Option<&dyn Widget<M>> {
        self.selected().map(|i| self.pages[i].content.as_ref())
    }

    fn active_mut(&mut self) -> Option<&mut (dyn Widget<M> + 'static)> {
        self.selected().map(|i| self.pages[i].content.as_mut())
    }
}

impl<K: PartialEq + 'static, M: 'static> Widget<M> for Pages<K, M> {
    fn measure(&mut self, fonts: &FontContext, width: f32) -> GuiResult<Measure> {
        let mut height = 0.0_f32;
        for page in &mut self.pages {
            height = height.max(page.content.measure(fonts, width)?.height);
        }
        Ok(Measure { width, height })
    }

    fn layout(&mut self, fonts: &FontContext, rect: Rect) -> GuiResult<()> {
        // All alternatives have valid hit targets immediately after changing
        // mode, including before the first redraw requested by that input.
        for page in &mut self.pages {
            page.content.layout(fonts, rect)?;
        }
        Ok(())
    }

    fn set_viewport(&mut self, rect: Rect) {
        for page in &mut self.pages {
            page.content.set_viewport(rect);
        }
    }

    fn handle_event(&mut self, event: Event<'_>) -> Update<M> {
        self.active_mut()
            .map_or_else(Update::none, |page| page.handle_event(event))
    }

    fn append_accessibility(
        &self,
        builder: &mut AccessibilityBuilder,
        path: &mut Vec<usize>,
        nodes: &mut Vec<NodeId>,
    ) {
        if let Some(index) = self.selected() {
            path.push(index);
            self.pages[index]
                .content
                .append_accessibility(builder, path, nodes);
            path.pop();
        }
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> Update<M> {
        if let Some((&index, child)) = path.split_first()
            && Some(index) == self.selected()
        {
            self.pages[index]
                .content
                .handle_accessibility_action(child, request)
        } else {
            Update::none()
        }
    }

    fn tab_start(&self) -> Option<TabStart> {
        self.active().and_then(Widget::tab_start)
    }

    fn has_focus(&self) -> bool {
        self.active().is_some_and(Widget::has_focus)
    }

    fn clear_focus(&mut self) -> bool {
        let mut changed = false;
        for page in &mut self.pages {
            changed |= page.content.clear_focus();
        }
        changed
    }

    fn focus_first(&mut self) -> bool {
        self.active_mut().is_some_and(Widget::focus_first)
    }

    fn focus_last(&mut self) -> bool {
        self.active_mut().is_some_and(Widget::focus_last)
    }

    fn advance_focus_within(&mut self, backwards: bool) -> bool {
        self.active_mut()
            .is_some_and(|page| page.advance_focus_within(backwards))
    }

    fn should_dispatch_tab_to_focused_child(&self, backwards: bool) -> bool {
        self.active()
            .is_some_and(|page| page.should_dispatch_tab_to_focused_child(backwards))
    }

    fn captures_pointer(&self) -> bool {
        self.active().is_some_and(Widget::captures_pointer)
    }

    fn focused_rect(&self) -> Option<Rect> {
        self.active().and_then(Widget::focused_rect)
    }

    fn ime_allowed(&self) -> bool {
        self.active().is_some_and(Widget::ime_allowed)
    }

    fn ime_cursor_area(&self) -> Option<ImeCursorArea> {
        self.active().and_then(Widget::ime_cursor_area)
    }

    fn contains_focused_text(&self, position: Point) -> bool {
        self.active()
            .is_some_and(|page| page.contains_focused_text(position))
    }

    fn editing(&self) -> Option<EditingContext> {
        self.active().and_then(Widget::editing)
    }

    fn frame_request(&self) -> FrameRequest {
        self.active()
            .map_or_else(FrameRequest::default, Widget::frame_request)
    }

    fn cursor_icon(&self) -> CursorIcon {
        self.active()
            .map_or(CursorIcon::Default, Widget::cursor_icon)
    }

    fn draw(&mut self, canvas: &Canvas, fonts: &FontContext, caret: bool) -> GuiResult<()> {
        self.active_mut()
            .map_or(Ok(()), |page| page.draw(canvas, fonts, caret))
    }
}
