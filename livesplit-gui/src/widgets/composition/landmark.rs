//! Structural landmarks around existing widget content. The child keeps its layout,
//! events and focus. The caller chooses the landmark by purpose and supplies its
//! localized name or a visible heading as the first accessible child.

use crate::{
    AccessibilityBuilder, EditingContext, FontContext, FrameRequest, GuiResult, ImeCursorArea,
    accessibility::{is_accessible_rect, rect_to_accesskit},
    graphics::{Canvas, Point, Rect},
    interaction::events::CursorIcon,
    widgets::{Event, FlexProperties, Measure, TabStart, Update, Widget},
};
use accesskit::{ActionRequest, Node, NodeId, Role};
use std::borrow::Cow;

enum Kind {
    Main,
    Named(Role, Cow<'static, str>),
    HeadedRegion,
}

/// Adds a non-focusable landmark when its child publishes accessible content.
/// Construction and ordinary event routing require no additional allocation.
pub struct Landmark<W> {
    kind: Kind,
    child: W,
    bounds: Rect,
}

impl<W> Landmark<W> {
    fn new(kind: Kind, child: W) -> Self {
        Self {
            kind,
            child,
            bounds: Rect::new_empty(),
        }
    }

    /// Identify the window's primary working area. Use once per document.
    pub fn main(child: W) -> Self {
        Self::new(Kind::Main, child)
    }

    /// Identify related editable fields with a caller-supplied name.
    pub fn form(label: impl Into<Cow<'static, str>>, child: W) -> Self {
        Self::new(Kind::Named(Role::Form, label.into()), child)
    }

    /// Identify a named section that merits a navigation stop in a screen reader.
    pub fn region(label: impl Into<Cow<'static, str>>, child: W) -> Self {
        Self::new(Kind::Named(Role::Region, label.into()), child)
    }

    /// Use the first accessible child, which must be the visible heading, as
    /// the name. Keep the heading available for heading navigation as well.
    pub fn headed_region(child: W) -> Self {
        Self::new(Kind::HeadedRegion, child)
    }
}

impl<Message, W: Widget<Message>> Widget<Message> for Landmark<W> {
    fn handle_event(&mut self, event: Event<'_>) -> Update<Message> {
        self.child.handle_event(event)
    }

    fn flex_properties(&self) -> FlexProperties {
        self.child.flex_properties()
    }

    fn append_accessibility(
        &self,
        builder: &mut AccessibilityBuilder,
        path: &mut Vec<usize>,
        nodes: &mut Vec<NodeId>,
    ) {
        if !is_accessible_rect(self.bounds) {
            return;
        }

        let mut children = Vec::new();
        path.push(0);
        self.child
            .append_accessibility(builder, path, &mut children);
        path.pop();
        let Some(&first) = children.first() else {
            return;
        };
        let mut node = match &self.kind {
            Kind::Main => Node::new(Role::Main),
            Kind::Named(role, name) => {
                let mut node = Node::new(*role);
                node.set_label(name.as_ref());
                node
            }
            Kind::HeadedRegion => {
                // The visible heading is the first accessible child by contract.
                // Its ID carries the translated name through each native adapter.
                let mut node = Node::new(Role::Region);
                node.push_labelled_by(first);
                node
            }
        };
        node.set_bounds(rect_to_accesskit(self.bounds));
        nodes.push(builder.push_node(path, node, children));
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> Update<Message> {
        match path.split_first() {
            Some((&0, rest)) => self.child.handle_accessibility_action(rest, request),
            _ => Update::none(),
        }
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

    fn should_dispatch_tab_to_focused_child(&self, backwards: bool) -> bool {
        self.child.should_dispatch_tab_to_focused_child(backwards)
    }

    fn frame_request(&self) -> FrameRequest {
        self.child.frame_request()
    }

    fn measure(&mut self, fonts: &FontContext, available_width: f32) -> GuiResult<Measure> {
        self.child.measure(fonts, available_width)
    }

    fn layout(&mut self, fonts: &FontContext, rect: Rect) -> GuiResult<()> {
        self.child.layout(fonts, rect)?;
        self.bounds = rect;
        Ok(())
    }

    fn draw(&mut self, canvas: &Canvas, fonts: &FontContext, caret_visible: bool) -> GuiResult<()> {
        self.child.draw(canvas, fonts, caret_visible)
    }

    fn ime_allowed(&self) -> bool {
        self.child.ime_allowed()
    }

    fn ime_cursor_area(&self) -> Option<ImeCursorArea> {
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
