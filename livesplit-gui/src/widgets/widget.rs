//! Widget event, measurement, rendering and focus/accessibility contracts.
//!
//! Implementations own local control behavior; the runtime owns native windows and
//! frame delivery. Callers borrow their UI-thread fonts and owner windows only for
//! each call, retaining one font-resource domain for a widget tree's cached layout.

use crate::{
    AccessibilityBuilder, ClickSettings, EditingContext, FontContext, FrameRequest, GuiResult,
    ImeCursorArea, Window,
    graphics::{Canvas, Point, Rect},
    interaction::events::{
        CursorIcon, ElementState, Ime, KeyEvent, ModifiersState, MouseButton, MouseScrollDelta,
        ScrollSource, TouchPhase,
    },
    text::editor::{EditCommand, KillBuffer, ScrollTarget},
    widgets::Measure,
};
use accesskit::{Action, ActionRequest, NodeId, TreeId};
use std::{rc::Rc, time::Instant};

// Widget updates carry the shared request unchanged. Its public widget path is
// retained while the geometry depends only on the lower scrolling vocabulary.
pub use crate::interaction::scroll::Request as ScrollRequest;

impl<'a> crate::NativeTextBodies<'a> {
    /// The event that lets each painted text field publish its body.
    pub fn event(self) -> Event<'a> {
        Event::PresentNativeText(self.0)
    }
}

impl<'a> crate::NativeSwitches<'a> {
    /// The event that lets each painted toggle publish its track.
    pub fn event(self) -> Event<'a> {
        Event::PresentNativeSwitches(self.0)
    }
}

/// The primary viewport is addressed directly. A press follows the captured
/// hit branch; a bare viewport around a leaf need not supply a Tab starting point.
#[derive(Clone, Copy)]
pub enum ScrollOrigin<'a> {
    Primary,
    Press(Option<&'a TabStart>),
}

#[derive(Clone)]
pub enum Event<'a> {
    /// A native text drag is hovering over, or being dropped into, a field.
    TextDrop(crate::TextDrop<'a>),
    /// A local file offered for copying at its native drag position.
    FileDrop(crate::FileDrop<'a>),
    /// Complete an accepted move in the field that initiated the drag.
    TextMoved(&'a std::rc::Rc<crate::TextDragOrigin>),
    /// Presentation-only hit test for the full value of a clipped label.
    InspectLabel(crate::widgets::LabelHit<'a>),
    /// A result for its source, delivered independently of current keyboard focus.
    PopupResult(&'a crate::PopupResult),
    /// Logical control focus, including explicit traversal and sibling blur.
    Focused(bool),
    /// Native window activation. Losing the key window need not end its logical
    /// text focus: AppKit text services can insert while their panel is key.
    /// Containers preserve this distinction when forwarding to their children.
    WindowFocused(bool),
    /// Visual activity of the owner and its native popup hierarchy. This does
    /// not change logical control focus or input-method ownership.
    SelectionActive(bool),
    ModifiersChanged(ModifiersState),
    CursorMoved {
        position: Point,
        window: &'a Window,
    },
    CursorLeft,
    /// Refresh hit testing after layout without physical motion. Handlers must
    /// only update pointer/hover state, never drag, select text, or emit actions.
    PointerPosition {
        position: Point,
    },
    Frame {
        now: Instant,
        window: &'a Window,
        /// The window's native scroll host. A viewport binds to it and
        /// forwards `scroll.child()` to its content.
        scroll: crate::ScrollFrame<'a>,
    },
    MouseInput {
        state: ElementState,
        button: MouseButton,
        position: Option<Point>,
        window: &'a Window,
        /// Cached platform limits in the same logical units as position. Input
        /// handlers must not replace these with native queries or fixed timings.
        click_settings: ClickSettings,
    },
    /// Wheel pixels have already been converted to logical window units. Keep
    /// native gesture boundaries intact so scroll areas can retain their target
    /// even when the pointer moves during a trackpad gesture. The source tells
    /// the wheel policy whether the delta may glide (`interaction::scroll::wheel`).
    MouseWheel {
        delta: &'a MouseScrollDelta,
        phase: TouchPhase,
        source: ScrollSource,
    },
    KeyboardInput(&'a KeyEvent),
    /// Follow the last primary press through the surviving widget tree without
    /// replaying a keystroke into an unfocused control, or address the
    /// designated main viewport when the window supplies the default.
    Scroll {
        target: ScrollTarget,
        origin: ScrollOrigin<'a>,
    },
    /// A value the platform text editor committed for one field. The field
    /// whose focus token it carries applies it; every other widget ignores it.
    /// This is input: applications synchronize control-bound state after it.
    #[doc(hidden)]
    NativeText(&'a crate::text::editor::native::Edit),
    /// Collect painted text field bodies for the window's native text editor,
    /// after a frame painted successfully, through
    /// [`crate::WindowPresentation::present_native_text`] rather than
    /// ordinary input dispatch. It carries no input.
    #[doc(hidden)]
    PresentNativeText(&'a crate::text::editor::native::Frame),
    /// Collect painted toggle tracks for the window's native switch host.
    /// Sent after a frame painted successfully, on backends with native
    /// switches, through [`crate::WindowPresentation::present_native_switches`]
    /// rather than ordinary input dispatch; widgets other than toggles ignore
    /// it.
    #[doc(hidden)]
    PresentNativeSwitches(&'a crate::host::switch::Frame),
    /// The user changed the native switch drawn over one toggle. That toggle
    /// applies the chosen value as its own state change, with its message;
    /// every other widget ignores it. This is input: applications synchronize
    /// control-bound state after it exactly as after a pointer click. Each
    /// event carries one click, so every change is synchronized on its own.
    NativeSwitchActivated(crate::NativeSwitch),
    /// An interpreted editing intention, delivered only along the focused path.
    /// Its originating key must not also be dispatched as raw keyboard input.
    Edit {
        command: EditCommand,
        repeat: bool,
        /// One session-owned buffer follows edits across fields and windows.
        /// Borrow it explicitly rather than discovering it through popup state.
        kill_buffer: &'a KillBuffer,
        /// Logical window-space clip supplied by enclosing scroll containers.
        /// None means the editor uses its own text bounds as the visible area.
        viewport: Option<Rect>,
    },
    /// Platform-recognized keyboard request for the focused control's context
    /// menu. The native owner is explicit so opening never waits for mouse motion
    /// or a later frame. Containers route this only along their focused branch.
    ContextMenu {
        window: &'a Window,
    },
    Ime(Ime),
}

impl Event<'_> {
    /// A committed text transfer may change a bound value. Merely moving
    /// over a field must never submit its draft or rebuild the control tree.
    pub fn is_text_transfer_edit(&self) -> bool {
        matches!(self, Self::TextMoved(_))
            || matches!(self, Self::TextDrop(drop) if drop.is_insertion())
    }

    /// Restrict an edit to this container's visible content. Nested viewports
    /// intersect clips rather than measuring a page through an outer clip.
    /// Other events retain their existing routing and coordinate system.
    pub fn with_edit_viewport(mut self, bounds: Rect) -> Self {
        if let Self::Edit { viewport, .. } = &mut self {
            *viewport = Some(viewport.map_or(bounds, |mut outer| {
                if outer.intersect(bounds) {
                    outer
                } else {
                    Rect::default()
                }
            }));
        }

        self
    }
}

/// Input state sampled by the window runner for this frame. Pointer coordinates
/// are logical window coordinates, and None means the cursor has left the window.
#[derive(Clone, Copy)]
pub struct RenderState {
    /// True when this owner or one of its owned popups has native focus.
    pub selection_active: bool,
    pub caret_visible: bool,
    pub pointer_position: Option<Point>,
}

impl Default for RenderState {
    fn default() -> Self {
        Self {
            selection_active: true,
            caret_visible: false,
            pointer_position: None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Update<Message> {
    pub needs_redraw: bool,
    /// A descendant or this widget owns the wheel input. Propagate this to
    /// enclosing viewports even at a scroll limit, where no redraw is needed.
    pub wheel_consumed: bool,
    /// Suppress fallback scrolling for this navigation key. A focused control
    /// can own Page or arrow keys even at a limit where it needs no redraw.
    /// A pane that supplies the fallback sets this when it moves.
    pub key_handled: bool,
    pub message: Option<Message>,
    /// A focused editor's intention for its nearest enclosing viewport.
    /// The viewport consumes this even at a boundary: no redraw is not the same
    /// as permission to scroll an outer viewport. Message mapping preserves it.
    pub scroll_request: Option<ScrollRequest>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct FlexProperties {
    pub grow: Option<f32>,
    pub shrink: Option<f32>,
    pub min_width: Option<f32>,
    pub min_height: Option<f32>,
}

impl<Message> Update<Message> {
    pub const fn none() -> Self {
        Self {
            needs_redraw: false,
            wheel_consumed: false,
            key_handled: false,
            message: None,
            scroll_request: None,
        }
    }

    pub const fn redraw() -> Self {
        Self {
            needs_redraw: true,
            wheel_consumed: false,
            key_handled: false,
            message: None,
            scroll_request: None,
        }
    }

    pub const fn with_message(message: Message) -> Self {
        Self {
            needs_redraw: false,
            wheel_consumed: false,
            key_handled: false,
            message: Some(message),
            scroll_request: None,
        }
    }

    pub const fn redraw_with(message: Message) -> Self {
        Self {
            needs_redraw: true,
            wheel_consumed: false,
            key_handled: false,
            message: Some(message),
            scroll_request: None,
        }
    }

    pub fn redraw_if(changed: bool) -> Self {
        if changed {
            Self::redraw()
        } else {
            Self::none()
        }
    }

    /// Test the outcome of keyboard dispatch before running a default action.
    /// Older controls may report their action as a message or an explicit
    /// scroll request. A redraw alone can also mean a changed focus outline.
    pub(crate) fn owns_key(&self) -> bool {
        self.key_handled || self.message.is_some() || self.scroll_request.is_some()
    }

    /// Suppress the enclosing pane's keyboard default, even when the action
    /// emits no message and needs no repaint (for example the last list row).
    pub const fn handled_key(mut self) -> Self {
        self.key_handled = true;
        self
    }

    /// A reading cursor can move independently of keyboard focus. Reveal
    /// its laid-out line through the usual enclosing viewport.
    pub(crate) fn reveal(rect: Rect) -> Self {
        Self {
            scroll_request: Some(ScrollRequest::ByAndReveal { delta: 0.0, rect }),
            ..Self::none()
        }
    }

    /// Ask the nearest viewport to scroll without changing the editor's caret.
    pub const fn scroll(target: ScrollTarget) -> Self {
        Self {
            needs_redraw: false,
            wheel_consumed: false,
            key_handled: false,
            message: None,
            scroll_request: Some(ScrollRequest::To(target)),
        }
    }

    /// Translate or clear a child's message while preserving its input and
    /// redraw results. Window controllers can change the message type here.
    pub fn replace_message<Next>(&self, message: Option<Next>) -> Update<Next> {
        Update {
            needs_redraw: self.needs_redraw,
            wheel_consumed: self.wheel_consumed,
            key_handled: self.key_handled,
            message,
            scroll_request: self.scroll_request,
        }
    }

    pub fn map_message<Next>(mut self, map: impl FnOnce(Message) -> Next) -> Update<Next> {
        let message = self.message.take().map(map);
        self.replace_message(message)
    }
}

/// Combine every update in child order, retaining the first message and scroll
/// request, along with redraws and wheel ownership from any child. A message
/// from an earlier child must not hide input results from a later one.
pub(crate) fn merge_updates<Message>(
    updates: impl IntoIterator<Item = Update<Message>>,
) -> Update<Message> {
    let mut merged = Update::none();

    for update in updates {
        merged.needs_redraw |= update.needs_redraw;
        merged.wheel_consumed |= update.wheel_consumed;
        merged.key_handled |= update.key_handled;
        if merged.message.is_none() {
            merged.message = update.message;
        }

        if merged.scroll_request.is_none() {
            merged.scroll_request = update.scroll_request;
        }
    }

    merged
}

/// Identity of one pointer starting point in a retained widget tree. Ancestors
/// can compare positions across dispatch or subtree replacement. Keeping this
/// identity never retains the widget, its data, or keyboard focus.
#[derive(Clone, Debug)]
pub struct TabStart(Rc<()>);

impl TabStart {
    // A deepest hit publishes one identity. Enclosing groups
    // share it. Drawing, hit testing on motion and ordinary Tab need no allocation.
    pub(crate) fn new() -> Self {
        Self(Rc::new(()))
    }
}

impl PartialEq for TabStart {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for TabStart {}

pub trait Widget<Message = ()> {
    /// Publish the final visible window-space clip after layout. This carries
    /// geometry only: it must not dispatch actions or change document content.
    /// Scroll containers intersect their viewport before forwarding to children.
    fn set_viewport(&mut self, _viewport: Rect) {}

    /// An ongoing pointer gesture must keep receiving movement outside a parent
    /// viewport's clip. Wrappers forward this query; passive hover refresh stays
    /// clipped and never advances the gesture.
    fn captures_pointer(&self) -> bool {
        false
    }

    fn handle_event(&mut self, event: Event<'_>) -> Update<Message>;

    fn flex_properties(&self) -> FlexProperties {
        FlexProperties::default()
    }

    fn append_accessibility(
        &self,
        _builder: &mut AccessibilityBuilder,
        _path: &mut Vec<usize>,
        _nodes: &mut Vec<NodeId>,
    ) {
    }

    fn handle_accessibility_action(
        &mut self,
        _path: &[usize],
        _request: &ActionRequest,
    ) -> Update<Message> {
        Update::none()
    }

    /// Replace a widget tree with a restyled tree of the same structure. A
    /// retained editing view already carries its own focus and composition.
    /// For controls whose focus lives in the widget, reuse the same logical
    /// action path. Walking the old tree is only necessary at replacement.
    fn replace_preserving_focus(&mut self, mut next: Self)
    where
        Self: Sized,
    {
        if !next.has_focus() && self.has_focus() {
            let mut builder = AccessibilityBuilder::new("", Rect::new_empty());
            let mut nodes = Vec::new();
            self.append_accessibility(&mut builder, &mut Vec::new(), &mut nodes);
            let (tree, paths) = builder.finish(nodes).into_parts();

            if let Some(path) = paths.get(&tree.focus) {
                let _ = next.handle_accessibility_action(
                    path,
                    &ActionRequest {
                        action: Action::Focus,
                        target_tree: TreeId::ROOT,
                        target_node: tree.focus,
                        data: None,
                    },
                );
            }
        }

        *self = next;
    }

    /// Position of the last primary press in this subtree's traversal order.
    /// Actual focus takes precedence. Wrappers forward the position alongside
    /// `advance_focus_within`; a surviving parent may retain a gap when its
    /// clicked child is removed.
    fn tab_start(&self) -> Option<TabStart> {
        None
    }

    fn has_focus(&self) -> bool {
        false
    }

    fn clear_focus(&mut self) -> bool {
        false
    }

    fn focus_first(&mut self) -> bool {
        false
    }

    fn focus_last(&mut self) -> bool {
        self.focus_first()
    }

    fn advance_focus_within(&mut self, _backwards: bool) -> bool {
        if self.has_focus() {
            self.clear_focus();
        }

        false
    }

    fn should_dispatch_tab_to_focused_child(&self, _backwards: bool) -> bool {
        false
    }

    fn frame_request(&self) -> FrameRequest {
        FrameRequest::default()
    }

    fn measure(&mut self, _fonts: &FontContext, _available_width: f32) -> GuiResult<Measure> {
        Ok(Measure::default())
    }

    fn layout(&mut self, _fonts: &FontContext, _rect: Rect) -> GuiResult<()> {
        Ok(())
    }

    fn draw(
        &mut self,
        _canvas: &Canvas,
        _fonts: &FontContext,
        _caret_visible: bool,
    ) -> GuiResult<()> {
        Ok(())
    }

    fn render(
        &mut self,
        canvas: &Canvas,
        fonts: &FontContext,
        width: f32,
        height: f32,
        state: RenderState,
    ) -> GuiResult<()> {
        // Publish visual activity explicitly, including to controls mounted while
        // the window was inactive. This allocation-free pass must not perform
        // editing, clipboard work or native focus changes.
        let activation = self.handle_event(Event::SelectionActive(state.selection_active));
        debug_assert!(activation.message.is_none() && activation.scroll_request.is_none());
        self.layout(fonts, Rect::from_xywh(0.0, 0.0, width, height))?;
        self.set_viewport(Rect::from_xywh(0.0, 0.0, width, height));

        // Replaced widgets and geometry changes cannot depend on a future OS
        // mouse move. Re-hit-test the final layout before drawing this frame.
        // A dedicated event avoids restarting drags or changing text selections
        // as replaying CursorMoved would. This pass must not emit commands.
        let update = self.handle_event(
            state
                .pointer_position
                .map_or(Event::CursorLeft, |position| Event::PointerPosition {
                    position,
                }),
        );

        debug_assert!(
            update.message.is_none(),
            "pointer refresh must not emit actions"
        );

        self.draw(canvas, fonts, state.caret_visible)
    }

    fn ime_allowed(&self) -> bool {
        false
    }

    /// Whether a primary press here edits the already-focused text body.
    /// A real blur can submit a draft, so containers ask before clearing focus.
    /// A clipped field or one of its separate buttons is not a text-body hit.
    fn contains_focused_text(&self, _position: Point) -> bool {
        false
    }

    /// Pure editing capabilities of the focused leaf. Wrappers forward only
    /// their active focused branch; non-text controls return None. No clipboard
    /// query, text export, style sampling or native resource belongs here.
    fn editing(&self) -> Option<EditingContext> {
        None
    }

    fn ime_cursor_area(&self) -> Option<ImeCursorArea> {
        None
    }

    fn focused_rect(&self) -> Option<Rect> {
        self.ime_cursor_area()
            .map(|area| Rect::from_xywh(area.position.x, area.position.y, area.size.0, area.size.1))
    }

    fn cursor_icon(&self) -> CursorIcon {
        CursorIcon::Default
    }
}
