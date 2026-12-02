//! Explicit retained text-input mounts across parent-tree replacement.
//!
//! The mounted view owns its editing controller; the model holds only a weak
//! cache. Build the replacement while the previous tree is alive, then drop the
//! previous mount before dispatching or painting. Never mount one model twice in
//! a live tree or reuse it with another popup producer. All access is confined to
//! the UI thread; callbacks must not reenter the same mounted view.

use crate::{
    AccessibilityBuilder, EditingContext, FontContext, FrameRequest, GuiResult, ImeCursorArea,
    accesskit::{ActionRequest, NodeId},
    graphics::{Canvas, Point, Rect},
    interaction::events::CursorIcon,
    text::editor::KillBuffer,
    widgets::{
        Event, FlexProperties, Measure, TooltipStyle, Update, Widget,
        controls::text_input::{TextInput, TextInputActionLabels, TextInputChrome},
    },
};
use std::{cell::RefCell, rc::Rc};

/// A mount of an existing input view, retaining focus, composition and menu IDs.
/// Its model does not keep this view alive after the final mount is dropped.
pub struct RetainedTextInput<T> {
    pub(crate) view: Rc<RefCell<TextInput<T>>>,
    #[cfg(win32_backend)]
    pub(crate) text_store: Rc<dyn crate::text::editor::editing::retained::Model>,
}

impl<T: TextInputChrome> RetainedTextInput<T> {
    pub(crate) fn from_view(view: Rc<RefCell<TextInput<T>>>) -> Self {
        Self {
            #[cfg(win32_backend)]
            text_store: Rc::new(Rc::downgrade(&view)),
            view,
        }
    }

    /// Show the caller's localized help for the password reveal button.
    #[cfg(win32_backend)]
    pub fn with_secret_tooltip(self, style: TooltipStyle) -> Self {
        self.view.borrow_mut().set_secret_tooltip(style);
        self
    }

    /// Inject the owner's shared UI-session buffer before dispatching input.
    /// Reusing a mount keeps its existing controller and other editing state.
    /// Interpreted edits use the session buffer supplied by their event instead.
    /// A platform text editor keeps its own kill ring and ignores the buffer.
    pub fn with_kill_buffer(self, buffer: KillBuffer) -> Self {
        self.view.borrow_mut().share_kill_buffer(buffer);
        self
    }

    /// Refresh caller-supplied numeric/suggestion help without recreating editing.
    pub fn with_action_tooltips(self, labels: TextInputActionLabels, style: TooltipStyle) -> Self {
        self.view.borrow_mut().set_action_tooltips(labels, style);
        self
    }

    fn with_view<Message, R>(&self, apply: impl FnOnce(&mut dyn Widget<Message>) -> R) -> R {
        apply(&mut *self.view.borrow_mut())
    }
}

impl<T: TextInputChrome, Message> Widget<Message> for RetainedTextInput<T> {
    fn handle_event(&mut self, event: Event<'_>) -> Update<Message> {
        self.with_view::<Message, _>(|child| child.handle_event(event))
    }

    fn flex_properties(&self) -> FlexProperties {
        self.with_view::<Message, _>(|child| child.flex_properties())
    }

    fn append_accessibility(
        &self,
        builder: &mut AccessibilityBuilder,
        path: &mut Vec<usize>,
        nodes: &mut Vec<NodeId>,
    ) {
        self.with_view::<Message, _>(|child| child.append_accessibility(builder, path, nodes));
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> Update<Message> {
        self.with_view::<Message, _>(|child| child.handle_accessibility_action(path, request))
    }

    fn captures_pointer(&self) -> bool {
        self.with_view::<Message, _>(|child| child.captures_pointer())
    }

    fn has_focus(&self) -> bool {
        self.with_view::<Message, _>(|child| child.has_focus())
    }

    fn clear_focus(&mut self) -> bool {
        self.with_view::<Message, _>(|child| child.clear_focus())
    }

    fn focus_first(&mut self) -> bool {
        self.with_view::<Message, _>(|child| child.focus_first())
    }

    fn focus_last(&mut self) -> bool {
        self.with_view::<Message, _>(|child| child.focus_last())
    }

    fn advance_focus_within(&mut self, backwards: bool) -> bool {
        self.with_view::<Message, _>(|child| child.advance_focus_within(backwards))
    }

    fn should_dispatch_tab_to_focused_child(&self, backwards: bool) -> bool {
        self.with_view::<Message, _>(|child| child.should_dispatch_tab_to_focused_child(backwards))
    }

    fn frame_request(&self) -> FrameRequest {
        self.with_view::<Message, _>(|child| child.frame_request())
    }

    fn measure(&mut self, fonts: &FontContext, available_width: f32) -> GuiResult<Measure> {
        self.with_view::<Message, _>(|child| child.measure(fonts, available_width))
    }

    fn layout(&mut self, fonts: &FontContext, rect: Rect) -> GuiResult<()> {
        self.with_view::<Message, _>(|child| child.layout(fonts, rect))
    }

    fn draw(&mut self, canvas: &Canvas, fonts: &FontContext, caret_visible: bool) -> GuiResult<()> {
        self.with_view::<Message, _>(|child| child.draw(canvas, fonts, caret_visible))
    }

    fn set_viewport(&mut self, viewport: Rect) {
        self.with_view::<Message, _>(|child| child.set_viewport(viewport));
    }

    fn ime_allowed(&self) -> bool {
        self.with_view::<Message, _>(|child| child.ime_allowed())
    }

    fn ime_cursor_area(&self) -> Option<ImeCursorArea> {
        self.with_view::<Message, _>(|child| child.ime_cursor_area())
    }

    fn contains_focused_text(&self, position: Point) -> bool {
        self.with_view::<Message, _>(|child| child.contains_focused_text(position))
    }

    fn editing(&self) -> Option<EditingContext> {
        let context = self.with_view::<Message, _>(|child| child.editing())?;
        #[cfg(win32_backend)]
        let context = EditingContext {
            text_store: Some(self.text_store.clone()),
            ..context
        };
        Some(context)
    }

    fn focused_rect(&self) -> Option<Rect> {
        self.with_view::<Message, _>(|child| child.focused_rect())
    }

    fn cursor_icon(&self) -> CursorIcon {
        self.with_view::<Message, _>(|child| child.cursor_icon())
    }
}
