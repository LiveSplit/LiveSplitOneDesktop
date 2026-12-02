//! Event, focus and accessibility routing shared by the multi-child containers
//! ([`crate::widgets::containers::flex::column::Column`], [`crate::widgets::containers::flex::row::Row`], [`crate::widgets::containers::form_table::Table`],
//! [`crate::widgets::containers::flex::wrap::Wrap`]).
//!
//! Each container retains its children and placement; its event router owns only
//! modifier and traversal state and borrows the slice for each dispatch. Collection queries
//! preserve child order and short-circuiting. This module does not own geometry,
//! native focus or frame scheduling, and callers must not reenter slice mutation.
//! Painting borrows the container's laid-out child rectangles only to skip
//! children that lie entirely outside the canvas clip.

use crate::{
    AccessibilityBuilder, EditingContext, FontContext, FrameRequest, GuiResult, ImeCursorArea,
    context_menu_mouse_requested,
    graphics::{Canvas, Point, Rect},
    interaction::{
        bindings::scroll,
        events::{
            CursorIcon, ElementState, Key, ModifiersState, MouseButton, MouseScrollDelta, NamedKey,
            ScrollSource, TouchPhase,
        },
        scroll::Target,
    },
    text::editor::EditCommand,
    widgets::{Event, ScrollOrigin, TabStart, Update, Widget, merge_updates},
};
use accesskit::{ActionRequest, NodeId};

#[derive(Default)]
pub(crate) struct ChildEventRouter {
    modifiers: ModifiersState,
    pub(crate) first_child_is_scroll_body: bool,
    // These collections retain their child order for their lifetime. Remember
    // the hit at press time so scrolling or a later layout cannot retarget Tab.
    tab_start: Option<Origin>,
}

pub(crate) enum PressHit {
    Background,
    Child(usize),
}

struct Origin {
    start: TabStart,
    position: Position,
}

#[derive(Clone, Copy)]
enum Position {
    // A group precedes its children. Removing a child likewise leaves a gap
    // immediately before whatever now occupies its position in the parent.
    Before(usize),
    At(usize),
    Within(usize),
}

// Cancellation carries no movement. Keep its immutable borrowed payload here
// so focus cleanup does not allocate or need a native window.
const CANCELLED_WHEEL_DELTA: MouseScrollDelta = MouseScrollDelta::wheel_steps(0.0, 0.0);

impl ChildEventRouter {
    /// Hit-test against the last layout. Geometry queries dispatch only to the
    /// topmost hit. A button press also uses that hit for traversal, while the
    /// usual pointer dispatch still lets siblings end editing and gestures.
    pub(crate) fn dispatch_in<Message>(
        &mut self,
        children: &mut [Box<dyn Widget<Message>>],
        bounds: Rect,
        rects: &[Rect],
        event: Event<'_>,
    ) -> Update<Message> {
        if let Event::MouseInput {
            state: ElementState::Pressed,
            button: MouseButton::Left,
            position,
            ..
        } = event
        {
            let hit = position
                .filter(|_| rects.len() == children.len())
                .and_then(|point| {
                    rects
                        .iter()
                        .rposition(|rect| rect.contains(point))
                        .map(PressHit::Child)
                        .or_else(|| bounds.contains(point).then_some(PressHit::Background))
                });
            return self.primary_press(children, hit, |children| {
                dispatch_mouse_input_to_children(
                    children,
                    event,
                    ElementState::Pressed,
                    MouseButton::Left,
                    position,
                )
            });
        }

        let point = match event {
            Event::InspectLabel(hit) => Some(hit.position()),
            Event::TextDrop(drop) => Some(drop.position()),
            Event::FileDrop(drop) => Some(drop.position),
            _ => None,
        };
        if let Some(point) = point {
            let Some(index) = rects.iter().rposition(|rect| rect.contains(point)) else {
                return Update::none();
            };
            let Some(child) = children.get_mut(index) else {
                return Update::none();
            };
            let mut update = child.handle_event(event.clone());
            if matches!(event, Event::TextDrop(drop) if drop.is_insertion() && drop.accepted()) {
                for (other, child) in children.iter_mut().enumerate() {
                    if other != index && child.has_focus() {
                        update.needs_redraw |= child.clear_focus();
                    }
                }
            }
            return update;
        }
        self.dispatch(children, event)
    }

    /// Remember the deepest hit from this press. Some owners send pointer input
    /// only to the selected row while flex and form containers broadcast it.
    /// Both use the same traversal order. Recording the position must preserve
    /// their event routing, blur hooks and returned messages.
    pub(crate) fn primary_press<Message>(
        &mut self,
        children: &mut [Box<dyn Widget<Message>>],
        hit: Option<PressHit>,
        dispatch: impl FnOnce(&mut [Box<dyn Widget<Message>>]) -> Update<Message>,
    ) -> Update<Message> {
        let previous = match hit {
            Some(PressHit::Child(index)) => children.get(index).and_then(|child| child.tab_start()),
            _ => None,
        };
        let update = dispatch(children);
        self.tab_start = hit.map(|hit| {
            let PressHit::Child(index) = hit else {
                return Origin {
                    start: TabStart::new(),
                    position: Position::Before(0),
                };
            };

            // A viewport can consume a press, for example on its scrollbar.
            // Descend only when this very press established a new position.
            match children.get(index).and_then(|child| child.tab_start()) {
                Some(start) if Some(&start) != previous.as_ref() => Origin {
                    start,
                    position: Position::Within(index),
                },
                _ => Origin {
                    start: TabStart::new(),
                    position: Position::At(index),
                },
            }
        });
        update
    }

    /// Use the same press identity as Tab, but only visit ancestors of the hit.
    /// A removed branch leaves a gap for traversal and no scroll target here.
    /// Scrolling does not consume the starting point or confer logical focus.
    fn scroll_from_press<Message>(
        &self,
        children: &mut [Box<dyn Widget<Message>>],
        target: Target,
    ) -> Update<Message> {
        let Some(origin) = &self.tab_start else {
            return Update::none();
        };
        match origin.position {
            Position::At(i) => children[i].handle_event(Event::Scroll {
                target,
                origin: ScrollOrigin::Press(None),
            }),
            Position::Within(i) if children[i].tab_start().as_ref() == Some(&origin.start) => {
                children[i].handle_event(Event::Scroll {
                    target,
                    origin: ScrollOrigin::Press(Some(&origin.start)),
                })
            }
            _ => Update::none(),
        }
    }

    /// Select the common collection policy without taking ownership of children.
    /// Modifier events still reach every child; only pressed Tab traverses, and
    /// ordinary keyboard events go to the first focused child. Pointer refresh
    /// remains a broadcast so layout changes update every child's hover state.
    pub(crate) fn dispatch<Message>(
        &mut self,
        children: &mut [Box<dyn Widget<Message>>],
        event: Event<'_>,
    ) -> Update<Message> {
        match &event {
            Event::TextDrop(drop) if drop.is_insertion() => dispatch_context_press(children, event),
            Event::ModifiersChanged(modifiers) => {
                self.modifiers = *modifiers;
                merge_updates(
                    children
                        .iter_mut()
                        .map(|child| child.handle_event(event.clone())),
                )
            }

            Event::KeyboardInput(key_event)
                if key_event.state == ElementState::Pressed
                    && matches!(key_event.logical_key.as_ref(), Key::Named(NamedKey::Tab)) =>
            {
                self.handle_tab_key(
                    children,
                    event,
                    self.modifiers.contains(ModifiersState::SHIFT),
                )
            }

            Event::Edit {
                command: EditCommand::NextField { backwards },
                ..
            } => self.handle_tab_key(children, event.clone(), *backwards),
            Event::KeyboardInput(key) => {
                let focused = children.iter().position(|child| child.has_focus());
                let Some(target) = scroll::target(key, self.modifiers) else {
                    return focused.map_or_else(Update::none, |i| children[i].handle_event(event));
                };
                let update = match focused {
                    Some(i) => children[i].handle_event(event),
                    None => self.scroll_from_press(children, target),
                };

                // A fixed footer and empty window chrome have no scrollable
                // ancestor. Their window can nominate its primary viewport,
                // corresponding to Blink's layout view at the end of the chain.
                if self.first_child_is_scroll_body && focused != Some(0) && !update.owns_key() {
                    let body = children[0].handle_event(Event::Scroll {
                        target,
                        origin: ScrollOrigin::Primary,
                    });
                    merge_updates([update, body])
                } else {
                    update
                }
            }
            Event::Scroll {
                target,
                origin: ScrollOrigin::Press(Some(start)),
            } if self
                .tab_start
                .as_ref()
                .is_some_and(|origin| &origin.start == *start) =>
            {
                self.scroll_from_press(children, *target)
            }
            Event::Scroll { .. } => Update::none(),
            Event::Edit { .. } | Event::ContextMenu { .. } => {
                dispatch_keyboard_to_focused_child(children, event)
            }
            Event::MouseInput {
                state,
                button,
                position,
                ..
            } => dispatch_mouse_input_to_children(
                children,
                event.clone(),
                *state,
                *button,
                *position,
            ),
            Event::Focused(focused) | Event::WindowFocused(focused) => {
                if matches!(event, Event::WindowFocused(false)) {
                    self.modifiers = ModifiersState::empty();
                }
                if matches!(event, Event::Focused(false)) {
                    self.tab_start = None;
                }

                // End gestures throughout the tree without turning native
                // activation into logical control blur. Text-service panels
                // retain a field's insertion target while their window is key.
                let cancel = if *focused {
                    Update::none()
                } else {
                    merge_updates(children.iter_mut().map(|child| {
                        child.handle_event(Event::MouseWheel {
                            delta: &CANCELLED_WHEEL_DELTA,
                            phase: TouchPhase::Cancelled,
                            // A cancellation moves nothing, so no policy
                            // depends on where it came from.
                            source: ScrollSource::Unknown,
                        })
                    }))
                };

                let focus = if matches!(event, Event::WindowFocused(_)) {
                    // Broadcast activation so unfocused text fields also know
                    // whether to paint an active ring when later focused.
                    merge_updates(
                        children
                            .iter_mut()
                            .map(|child| child.handle_event(event.clone())),
                    )
                } else {
                    Update::redraw_if(dispatch_focus_to_children(children, *focused))
                };
                merge_updates([cancel, focus])
            }

            _ => merge_updates(
                children
                    .iter_mut()
                    .map(|child| child.handle_event(event.clone())),
            ),
        }
    }
}

pub(crate) fn has_focus_in_children<Message>(children: &[Box<dyn Widget<Message>>]) -> bool {
    children.iter().any(|child| child.has_focus())
}

pub(crate) fn captures_pointer_in_children<Message>(children: &[Box<dyn Widget<Message>>]) -> bool {
    children.iter().any(|child| child.captures_pointer())
}

/// Logical pixels a child may paint beyond its laid-out rectangle and still be
/// drawn when only that margin reaches into the clip. Controls stay inside
/// their rectangles apart from the shared two-pixel focus stroke, antialiased
/// edges and ellipsis overhang; sixteen pixels covers those with room to
/// spare, while still skipping the rows a long scrolled list holds off-screen.
const DRAW_CULL_MARGIN: f32 = 16.0;

/// Draw children in order, skipping those whose rectangle (grown by
/// [`DRAW_CULL_MARGIN`]) misses the canvas clip. A scrolled viewport clips to
/// its visible area, so a long list paints only the rows that can show instead
/// of shaping and drawing text for every row on each frame.
///
/// `rects` are the rectangles the children were last laid out in, in child
/// order. Without one per child (before the first layout) every child draws.
pub(crate) fn draw_children_in_clip<Message>(
    children: &mut [Box<dyn Widget<Message>>],
    rects: &[Rect],
    canvas: &Canvas,
    fonts: &FontContext,
    caret_visible: bool,
) -> GuiResult<()> {
    if rects.len() != children.len() {
        for child in children {
            child.draw(canvas, fonts, caret_visible)?;
        }

        return Ok(());
    }

    // An empty clip shows nothing, so no child needs to draw.
    let Some(clip) = canvas.local_clip_bounds() else {
        return Ok(());
    };

    for (child, rect) in children.iter_mut().zip(rects) {
        if clip.intersects(rect.with_outset((DRAW_CULL_MARGIN, DRAW_CULL_MARGIN))) {
            child.draw(canvas, fonts, caret_visible)?;
        }
    }

    Ok(())
}

pub(crate) fn set_viewport_in_children<Message>(
    children: &mut [Box<dyn Widget<Message>>],
    viewport: Rect,
) {
    for child in children {
        child.set_viewport(viewport);
    }
}

pub(crate) fn frame_request_in_children<Message>(
    children: &[Box<dyn Widget<Message>>],
) -> FrameRequest {
    // Animation and the earliest independent deadline both survive aggregation.
    children
        .iter()
        .map(|child| child.frame_request())
        .fold(FrameRequest::default(), FrameRequest::merge)
}

pub(crate) fn ime_allowed_in_children<Message>(children: &[Box<dyn Widget<Message>>]) -> bool {
    children.iter().any(|child| child.ime_allowed())
}

pub(crate) fn contains_focused_text<Message>(
    children: &[Box<dyn Widget<Message>>],
    position: Point,
) -> bool {
    children
        .iter()
        .any(|child| child.contains_focused_text(position))
}

pub(crate) fn editing_in_children<Message>(
    children: &[Box<dyn Widget<Message>>],
) -> Option<EditingContext> {
    // Each child exposes only its focused editor. Asking has_focus separately
    // would walk each descendant subtree twice during snapshot publication.
    children.iter().find_map(|child| child.editing())
}

pub(crate) fn ime_cursor_area_in_children<Message>(
    children: &[Box<dyn Widget<Message>>],
) -> Option<ImeCursorArea> {
    children.iter().find_map(|child| child.ime_cursor_area())
}

pub(crate) fn focused_rect_in_children<Message>(
    children: &[Box<dyn Widget<Message>>],
) -> Option<Rect> {
    children.iter().find_map(|child| child.focused_rect())
}

pub(crate) fn cursor_icon_in_children<Message>(
    children: &[Box<dyn Widget<Message>>],
) -> CursorIcon {
    children
        .iter()
        .find_map(|child| {
            let icon = child.cursor_icon();
            (icon != CursorIcon::Default).then_some(icon)
        })
        .unwrap_or(CursorIcon::Default)
}

pub(crate) fn append_accessibility_children<Message>(
    children: &[Box<dyn Widget<Message>>],
    builder: &mut AccessibilityBuilder,
    path: &mut Vec<usize>,
    nodes: &mut Vec<NodeId>,
) {
    for (index, child) in children.iter().enumerate() {
        path.push(index);
        child.append_accessibility(builder, path, nodes);
        path.pop();
    }
}

pub(crate) fn route_accessibility_action<Message>(
    children: &mut [Box<dyn Widget<Message>>],
    path: &[usize],
    request: &ActionRequest,
) -> Update<Message> {
    let Some((&index, rest)) = path.split_first() else {
        return Update::none();
    };

    route_accessibility_to_child(children, index, rest, request)
}

/// Dispatch to an already resolved child and reconcile focus across its siblings.
pub(crate) fn route_accessibility_to_child<Message>(
    children: &mut [Box<dyn Widget<Message>>],
    index: usize,
    rest: &[usize],
    request: &ActionRequest,
) -> Update<Message> {
    // An action can outlive the accessibility tree that supplied its path.
    // Reject a removed child before clearing live siblings, otherwise a stale
    // focus request silently blurs the current control without a redraw.
    if index >= children.len() {
        return Update::none();
    }

    let mut update = children[index].handle_accessibility_action(rest, request);

    // Activating an accessible subcontrol can focus its editor without sending
    // Action::Focus (for example a suggestion arrow or numeric spinner). Observe
    // the child's resulting focus instead of guessing from the action kind, so
    // keyboard and IME routing cannot keep an earlier sibling as their target.
    // Actions that leave the child unfocused preserve the existing editor. This
    // scan runs only for accessibility actions and allocates no frame storage.
    if children[index].has_focus() {
        for (child_index, child) in children.iter_mut().enumerate() {
            // clear_focus also runs blur hooks and cancels hover help. Only
            // siblings actually losing focus should receive that transition.
            if child_index != index && child.has_focus() {
                update.needs_redraw |= child.clear_focus();
            }
        }
    }

    update
}

pub(crate) fn dispatch_keyboard_to_focused_child<Message>(
    children: &mut [Box<dyn Widget<Message>>],
    event: Event<'_>,
) -> Update<Message> {
    for child in children {
        if child.has_focus() {
            return child.handle_event(event);
        }
    }

    Update::none()
}

pub(crate) fn dispatch_mouse_input_to_children<Message>(
    children: &mut [Box<dyn Widget<Message>>],
    event: Event<'_>,
    state: ElementState,
    button: MouseButton,
    position: Option<Point>,
) -> Update<Message> {
    if context_menu_mouse_requested(state, button) {
        return dispatch_context_press(children, event);
    }

    // Clearing before dispatch submits drafts and loses the selection anchor.
    // Only a press in the current text body continues that editing session.
    let cleared_focus = state == ElementState::Pressed
        && button == MouseButton::Left
        && !position.is_some_and(|point| contains_focused_text(children, point))
        && clear_focus_in_children(children);

    let mut update = merge_updates(
        children
            .iter_mut()
            .map(|child| child.handle_event(event.clone())),
    );

    update.needs_redraw |= cleared_focus;
    update
}

/// Opening a text context menu may focus the field under the pointer. Wait for
/// it to take focus before blurring the old editor: right-clicking selected
/// text in the same field must preserve the selection for Copy or Cut.
fn dispatch_context_press<Message>(
    children: &mut [Box<dyn Widget<Message>>],
    event: Event<'_>,
) -> Update<Message> {
    let previous = children.iter().position(|child| child.has_focus());
    let mut gained_focus = false;
    let mut update = merge_updates(children.iter_mut().enumerate().map(|(index, child)| {
        let update = child.handle_event(event.clone());
        if Some(index) != previous && child.has_focus() {
            gained_focus = true;
        }
        update
    }));

    if gained_focus && let Some(index) = previous {
        update.needs_redraw |= children[index].clear_focus();
    }
    update
}

pub(crate) fn dispatch_focus_to_children<Message>(
    children: &mut [Box<dyn Widget<Message>>],
    focused: bool,
) -> bool {
    if focused {
        false
    } else {
        clear_focus_in_children(children)
    }
}

fn clear_focus_in_children<Message>(children: &mut [Box<dyn Widget<Message>>]) -> bool {
    let mut changed = false;

    for child in children {
        if child.has_focus() {
            changed |= child.clear_focus();
        }
    }

    changed
}

fn focus_first_in_children<Message>(children: &mut [Box<dyn Widget<Message>>]) -> bool {
    for child in children {
        if child.focus_first() {
            return true;
        }
    }

    false
}

fn focus_last_in_children<Message>(children: &mut [Box<dyn Widget<Message>>]) -> bool {
    for child in children.iter_mut().rev() {
        if child.focus_last() {
            return true;
        }
    }

    false
}

impl ChildEventRouter {
    pub(crate) fn clear_focus<Message>(
        &mut self,
        children: &mut [Box<dyn Widget<Message>>],
    ) -> bool {
        self.tab_start = None;
        clear_focus_in_children(children)
    }

    pub(crate) fn focus_first<Message>(
        &mut self,
        children: &mut [Box<dyn Widget<Message>>],
    ) -> bool {
        self.tab_start = None;
        focus_first_in_children(children)
    }

    pub(crate) fn focus_last<Message>(
        &mut self,
        children: &mut [Box<dyn Widget<Message>>],
    ) -> bool {
        self.tab_start = None;
        focus_last_in_children(children)
    }

    pub(crate) fn tab_start(&self) -> Option<TabStart> {
        // This group's own position survives even when a deeper group is gone.
        // Its parent can therefore descend as far as the surviving tree allows.
        self.tab_start.as_ref().map(|origin| origin.start.clone())
    }

    pub(crate) fn forget_tab_start(&mut self) {
        self.tab_start = None;
    }

    /// Replacing a child is removal followed by insertion at the same boundary.
    /// The new subtree may be entered going forward, starting at its first
    /// control. Going backward begins with the preceding sibling.
    pub(crate) fn child_replaced(&mut self, index: usize) {
        if let Some(origin) = &mut self.tab_start
            && matches!(origin.position, Position::At(i) | Position::Within(i) if i == index)
        {
            origin.position = Position::Before(index);
        }
    }

    /// Exhaust the current branch before searching its siblings. Only the
    /// router receiving Tab wraps, so nesting never traps focus in one row.
    pub(crate) fn advance_focus_within<Message>(
        &mut self,
        children: &mut [Box<dyn Widget<Message>>],
        backwards: bool,
    ) -> bool {
        let start = self.tab_start.take();
        let position = if let Some(i) = children.iter().position(|child| child.has_focus()) {
            Position::Within(i)
        } else if let Some(origin) = start {
            match origin.position {
                Position::Within(i)
                    if children.get(i).and_then(|child| child.tab_start()).as_ref()
                        != Some(&origin.start) =>
                {
                    Position::Before(i)
                }
                position => position,
            }
        } else {
            return false;
        };

        let boundary = match position {
            Position::Before(i) => i,
            Position::Within(i) if children[i].advance_focus_within(backwards) => return true,
            Position::Within(i) | Position::At(i) => i + usize::from(!backwards),
        };
        let (before, after) = children.split_at_mut(boundary.min(children.len()));
        if backwards {
            focus_last_in_children(before)
        } else {
            focus_first_in_children(after)
        }
    }

    fn handle_tab_key<Message>(
        &mut self,
        children: &mut [Box<dyn Widget<Message>>],
        event: Event<'_>,
        backwards: bool,
    ) -> Update<Message> {
        if should_dispatch_tab_to_focused_child(children, backwards) {
            self.tab_start = None;
            return dispatch_keyboard_to_focused_child(children, event);
        }

        let moved = self.advance_focus_within(children, backwards)
            || if backwards {
                focus_last_in_children(children)
            } else {
                focus_first_in_children(children)
            };
        Update::redraw_if(moved)
    }
}

pub(crate) fn should_dispatch_tab_to_focused_child<Message>(
    children: &[Box<dyn Widget<Message>>],
    backwards: bool,
) -> bool {
    children
        .iter()
        .find(|child| child.has_focus())
        .is_some_and(|child| child.should_dispatch_tab_to_focused_child(backwards))
}
