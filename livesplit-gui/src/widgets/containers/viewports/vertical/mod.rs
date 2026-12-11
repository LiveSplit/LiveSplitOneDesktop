//! A single-child vertical viewport, with optional dialog panel chrome.
//!
//! Retained tracks fit in the viewport or child padding. Native tracks use
//! the host's metrics so content can reflow beside a non-overlay scrollbar.
//! Fixed-width sidebars may place overflow chrome in a caller-reserved gap.
//! Wheel ownership and native scrolling are independent of that choice.

use crate::{
    AccessibilityBuilder, EditingContext, FontContext, FrameRequest, GuiResult, ImeCursorArea,
    graphics::{Canvas, Point, Rect},
    interaction::{
        events::{
            CursorIcon, ElementState, Key, ModifiersState, MouseButton, MouseScrollDelta, NamedKey,
            ScrollSource, TouchPhase,
        },
        scroll::Target,
    },
    text::editor::EditCommand,
    widgets::{
        Event, FlexProperties, Measure, PanelStyle, ScrollOrigin, ScrollRequest, ScrollState,
        TabStart, Update, Widget,
        containers::{
            layout::geometry,
            viewports::{
                FocusReveal, keyboard,
                panel::{self, Lane, ScrollablePanelLayout},
                wheel_gesture::WheelGesture,
            },
        },
    },
};
use accesskit::{Action, ActionRequest, NodeId};
use std::{cell::Cell, rc::Rc};

// Dialog controls can paint focus rings two logical pixels past the panel.
const PANEL_FOCUS_BLEED: f32 = 2.0;

#[cfg(test)]
mod tests;

/// Whether a wheel packet's pointer position lies over the viewport. A
/// gesture's `Started` packet latches it until the gesture ends, so a
/// touchpad swipe keeps its target when the pointer leaves or enters the
/// viewport. Packets without a `Started` phase, such as ordinary Win32 wheel
/// notches, are hit tested one by one. `WheelGesture::route` handles
/// cancellation, and `WheelGesture::claim` decides whether the viewport, its
/// child or an ancestor consumes the motion.
#[derive(Clone, Copy)]
enum WheelTarget {
    /// The pointer was outside: the viewport and its child ignore the packet.
    Outside,
    /// The pointer was over the viewport: its child sees the packet first.
    Inside,
}

#[derive(Clone, Copy)]
enum ViewportSizing {
    Fill,
    Overlay { width: f32 },
    ExternalScrollbar { width: f32, gap: f32 },
}

/// A viewport without panel decoration, including fixed-width button rails.
pub type ScrollViewport<Message> = VerticalViewport<Message, false>;
/// A dialog viewport that paints its background and leaves room for focus rings.
pub type ScrollPanel<Message> = VerticalViewport<Message, true>;

/// A vertical viewport's last displayed offset in logical pixels. Owners
/// may request a restore before replacing content. The viewport clamps it
/// against the new child's measured height on the next layout.
#[derive(Clone, Default)]
pub struct ScrollPosition(Rc<Cell<Position>>);

#[derive(Clone, Copy)]
enum Position {
    Displayed(f32),
    Requested(f32),
}

impl Default for Position {
    fn default() -> Self {
        Self::Displayed(0.0)
    }
}

impl ScrollPosition {
    /// Includes a pending restore if another navigation precedes layout.
    pub fn offset(&self) -> f32 {
        match self.0.get() {
            Position::Displayed(offset) | Position::Requested(offset) => offset,
        }
    }

    /// The owner schedules layout after changing the destination.
    pub fn restore(&self, offset: f32) {
        self.0.set(Position::Requested(offset));
    }
}

/// Both surfaces have identical scrolling, event routing and layout. Only the
/// backdrop and focus-ring clip depend on the decoration.
pub struct VerticalViewport<Message, const PANEL: bool> {
    style: PanelStyle,
    child: Box<dyn Widget<Message>>,
    scroll: ScrollState,
    position: Option<ScrollPosition>,
    modifiers: ModifiersState,
    wheel_gesture: WheelGesture<WheelTarget>,
    layout: Option<ScrollablePanelLayout>,
    rect: Rect,
    cursor_in_bounds: bool,
    last_press: keyboard::Press<()>,
    pending_scroll_to_focus: bool,
    sizing: ViewportSizing,
}

impl<Message> ScrollViewport<Message> {
    /// Overlay the scrollbar on the trailing `width` logical pixels of the
    /// child. Callers keep controls out of this space using their own padding,
    /// so row backgrounds can reach the frame even while the thumb is visible.
    pub fn with_scrollbar_over_child_padding(mut self, width: f32) -> Self {
        self.sizing = ViewportSizing::Overlay {
            width: width.max(0.0),
        };
        self
    }

    /// Keep exactly `width` logical pixels, drawing overflow chrome in the next
    /// `gap` pixels instead of subtracting a scrollbar lane from the content.
    ///
    /// The parent must reserve that trailing gap (for example with row spacing)
    /// and permit painting/input there. Measurement excludes the gap; flex growth
    /// and shrink are disabled. The child retains the same width with or without
    /// overflow, so scrollbar visibility cannot cause a reflow feedback loop.
    /// Negative dimensions clamp to zero; the track narrows to fit a small gap.
    pub fn fixed_width_with_external_scrollbar(mut self, width: f32, gap: f32) -> Self {
        self.sizing = ViewportSizing::ExternalScrollbar {
            width: width.max(0.0),
            gap: gap.max(0.0),
        };

        self
    }
}

impl<Message, const PANEL: bool> VerticalViewport<Message, PANEL> {
    pub fn new<W>(style: PanelStyle, child: W) -> Self
    where
        W: Widget<Message> + 'static,
    {
        Self {
            style,
            child: Box::new(child),
            scroll: ScrollState::new(),
            position: None,
            modifiers: ModifiersState::empty(),
            wheel_gesture: WheelGesture::default(),
            layout: None,
            rect: Rect::new_empty(),
            cursor_in_bounds: false,
            last_press: keyboard::Press::Outside,
            pending_scroll_to_focus: false,
            sizing: ViewportSizing::Fill,
        }
    }

    /// Share the offset with the owner of this viewport on the UI thread.
    pub fn with_position(mut self, position: ScrollPosition) -> Self {
        self.position = Some(position);
        self
    }

    fn paint_clip(&self, panel_rect: Rect) -> Rect {
        // The padding scrolls with the content. An AppKit bounce must not
        // expose the child in the focus-ring bleed outside a decorated panel.
        if PANEL && !self.scroll.is_native() {
            Rect::from_xywh(
                panel_rect.left - PANEL_FOCUS_BLEED,
                panel_rect.top - PANEL_FOCUS_BLEED,
                panel_rect.width() + PANEL_FOCUS_BLEED * 2.0,
                panel_rect.height() + PANEL_FOCUS_BLEED * 2.0,
            )
        } else {
            panel_rect
        }
    }

    fn contains_cursor_position(&self, position: Point) -> bool {
        position.x >= self.rect.left
            && position.x
                <= self.rect.right
                    + match self.sizing {
                        ViewportSizing::ExternalScrollbar { gap, .. }
                            if self
                                .layout
                                .as_ref()
                                .is_some_and(|layout| layout.scrollbar.is_some()) =>
                        {
                            gap
                        }

                        _ => 0.0,
                    }
            && position.y >= self.rect.top
            && position.y <= self.rect.bottom
    }

    fn lane(&self, panel: Rect) -> Lane {
        match self.sizing {
            ViewportSizing::Fill => Lane::Padding,
            ViewportSizing::Overlay { width } => Lane::Explicit(Rect::new(
                (panel.right - self.style.content_padding.right - width).max(panel.left),
                panel.top,
                (panel.right - self.style.content_padding.right).max(panel.left),
                panel.bottom,
            )),
            ViewportSizing::ExternalScrollbar { gap, .. } => Lane::Explicit(Rect::from_xywh(
                self.rect.right,
                panel.top,
                gap,
                panel.height(),
            )),
        }
    }

    fn pointer_over_track(&self) -> bool {
        self.cursor_in_bounds
            && self.layout.is_some_and(|layout| {
                layout.scrollbar_track_contains(self.scroll.cursor_position())
            })
    }

    fn scrollbar_highlighted(&self) -> bool {
        self.layout
            .and_then(|layout| layout.scrollbar)
            .is_some_and(|bar| {
                bar.highlighted(
                    self.cursor_in_bounds.then(|| self.scroll.cursor_position()),
                    self.scroll.is_dragging(),
                )
            })
    }

    fn sync_scroll_to_focused_area(&mut self) -> bool {
        let Some(layout) = self.layout.as_ref() else {
            return false;
        };

        let Some(focused_rect) = self.child.focused_rect().or_else(|| {
            self.child.ime_cursor_area().map(|area| {
                Rect::from_xywh(area.position.x, area.position.y, area.size.0, area.size.1)
            })
        }) else {
            return false;
        };

        self.scroll.ensure_visible(
            focused_rect.top,
            focused_rect.bottom,
            (layout.content_rect().top, layout.content_rect().bottom),
        )
    }

    fn request_scroll_to_focus(&mut self) {
        self.pending_scroll_to_focus = true;
    }

    fn flush_pending_scroll_to_focus(&mut self) -> bool {
        if !self.pending_scroll_to_focus {
            return false;
        }

        let changed = self.sync_scroll_to_focused_area();

        if self.layout.is_some() {
            self.pending_scroll_to_focus = false;
        }

        changed
    }

    fn handle_child_event(&mut self, event: Event<'_>, reveal: FocusReveal) -> Update<Message> {
        let event = if let Some(layout) = self.layout.as_ref() {
            event.with_edit_viewport(layout.content_rect())
        } else {
            event
        };
        let mut update = self.child.handle_event(event);

        if reveal == FocusReveal::Reveal {
            self.request_scroll_to_focus();
        }

        update.needs_redraw |= self.flush_pending_scroll_to_focus();

        // Apply after pending focus visibility so it cannot undo deliberate
        // scrolling.
        self.consume_scroll_request(&mut update);
        update
    }

    /// Apply a child's explicit scroll request (a reveal, a page) here, at
    /// the nearest viewport, even where the offset cannot change, so that no
    /// outer viewport acts on it too. Keyboard and pointer events and
    /// accessibility actions both deliver such requests: an assistive
    /// technology selecting text out of view expects it revealed.
    fn consume_scroll_request(&mut self, update: &mut Update<Message>) {
        if let Some(request) = update.scroll_request.take() {
            update.needs_redraw |= self.apply_scroll_request(request);
        }
    }

    fn scroll_from(&mut self, target: Target, origin: ScrollOrigin<'_>) -> Update<Message> {
        let Some(child) = self
            .last_press
            .route(target, origin, |(), event| self.child.handle_event(event))
        else {
            return Update::none();
        };
        keyboard::finish(child, target, |request| self.apply_scroll_request(request))
    }

    fn apply_scroll_request(&mut self, request: ScrollRequest) -> bool {
        let viewport = self
            .layout
            .as_ref()
            .map_or_default(|layout| layout.content_rect());
        self.scroll
            .apply_request(request, viewport, self.style.keyboard_glide)
    }

    /// Pointer motion and synthetic position refreshes: drag the scrollbar,
    /// or route the pointer to the child over its content. A child that
    /// captures the pointer keeps receiving physical motion anywhere, even
    /// over the track or out of bounds. Otherwise the child is told the
    /// pointer left when it crosses onto the track or out of bounds, and a
    /// synthetic refresh outside the content tells it again.
    fn handle_pointer_position(&mut self, event: Event<'_>, position: Point) -> Update<Message> {
        let was_highlighted = self.scrollbar_highlighted();
        let was_on_track = self.pointer_over_track();
        let cursor_in_bounds = self.contains_cursor_position(position);
        let scroll_changed = if matches!(event, Event::CursorMoved { .. }) {
            self.scroll
                .handle_cursor_moved(self.layout.as_ref(), position)
        } else {
            self.scroll.set_pointer_position(position);
            false
        };

        let crossed_bounds = self.cursor_in_bounds != cursor_in_bounds;
        self.cursor_in_bounds = cursor_in_bounds;
        let on_track = self.pointer_over_track();
        let bounds_changed = crossed_bounds || was_highlighted != self.scrollbar_highlighted();

        if self.scroll.is_dragging() {
            Update::redraw_if(scroll_changed)
        } else if (cursor_in_bounds && !on_track)
            || (matches!(event, Event::CursorMoved { .. }) && self.child.captures_pointer())
        {
            let mut update = self.handle_child_event(event, FocusReveal::Keep);
            update.needs_redraw |= scroll_changed || bounds_changed;
            update
        } else {
            let mut update = Update::redraw_if(bounds_changed);

            if bounds_changed
                || was_on_track != on_track
                || matches!(event, Event::PointerPosition { .. })
            {
                update.needs_redraw |= self.child.handle_event(Event::CursorLeft).needs_redraw;
            }

            update
        }
    }

    /// A mouse button: the scrollbar takes primary presses on its track and
    /// the primary button's events while it drags. The child gets the other
    /// presses over its content and every other release, wherever the
    /// pointer is, so that no drag inside it is left unfinished.
    fn handle_mouse_input(
        &mut self,
        event: Event<'_>,
        state: ElementState,
        button: MouseButton,
        position: Option<Point>,
    ) -> Update<Message> {
        let was_highlighted = self.scrollbar_highlighted();
        if let Some(point) = position {
            // A native button event can be the first event at this
            // position. Update the hit without advancing a captured drag.
            self.scroll.set_pointer_position(point);
            self.cursor_in_bounds = self.contains_cursor_position(point);
        }
        let on_bar = self.pointer_over_track();
        if button == MouseButton::Left && state == ElementState::Pressed {
            self.last_press = if !self.cursor_in_bounds {
                keyboard::Press::Outside
            } else if on_bar || self.scroll.is_dragging() {
                keyboard::Press::Chrome
            } else {
                self.scroll.cancel_glide();
                keyboard::Press::Content(())
            };
        }
        let mut update = if button == MouseButton::Left
            && (self.scroll.is_dragging() || (state == ElementState::Pressed && on_bar))
        {
            Update::redraw_if(
                self.scroll
                    .handle_mouse_input(self.layout.as_ref(), state, button),
            )
        } else if state == ElementState::Released || self.cursor_in_bounds {
            // A release may cross the clip without an intervening move. End
            // ordinary presses before forwarding it so a child's offscreen
            // rectangle cannot claim the click. Captured drags still receive
            // their final coordinates, and every child can finish its release.
            let cancelled = button == MouseButton::Left
                && state == ElementState::Released
                && (!self.cursor_in_bounds || on_bar)
                && !self.child.captures_pointer()
                && self.child.handle_event(Event::CursorLeft).needs_redraw;
            let mut update = self.handle_child_event(event, FocusReveal::Keep);
            update.needs_redraw |= cancelled;
            update
        } else {
            Update::none()
        };
        update.needs_redraw |= was_highlighted != self.scrollbar_highlighted();
        update
    }

    /// A wheel packet, routed by `WheelGesture::route`: a gesture's packets
    /// follow the target it started over, packets without a start phase are
    /// hit tested one by one, and cancellation reaches the child whatever
    /// the target. `WheelGesture::claim` then decides whether the child, this
    /// viewport or an ancestor consumes the motion.
    fn handle_mouse_wheel(
        &mut self,
        event: Event<'_>,
        delta: &MouseScrollDelta,
        phase: TouchPhase,
        source: ScrollSource,
    ) -> Update<Message> {
        let hit = if self.cursor_in_bounds {
            WheelTarget::Inside
        } else {
            WheelTarget::Outside
        };

        match self.wheel_gesture.route(phase, hit) {
            Some(WheelTarget::Outside) => Update::none(),
            Some(WheelTarget::Inside) => {
                let mut update = self.handle_child_event(event, FocusReveal::Keep);
                if self.wheel_gesture.claim(
                    delta,
                    0.0,
                    self.scroll.max_scroll_offset(),
                    &mut update,
                ) {
                    update.needs_redraw |=
                        self.scroll
                            .handle_mouse_wheel(delta, source, self.style.wheel_glide);
                }
                update
            }
            // Cancellation must reach nested areas even when this
            // wrapper was not a target; no scroll delta is applied.
            None => self.handle_child_event(event, FocusReveal::Keep),
        }
    }
}

impl<Message, const PANEL: bool> Widget<Message> for VerticalViewport<Message, PANEL> {
    fn flex_properties(&self) -> FlexProperties {
        match self.sizing {
            ViewportSizing::Fill | ViewportSizing::Overlay { .. } => FlexProperties::default(),
            ViewportSizing::ExternalScrollbar { width, .. } => FlexProperties {
                grow: Some(0.0),
                shrink: Some(0.0),
                min_width: Some(width),
                ..Default::default()
            },
        }
    }

    fn handle_event(&mut self, event: Event<'_>) -> Update<Message> {
        if let Event::Scroll { target, origin } = event {
            return self.scroll_from(target, origin);
        }
        if let Some(target) = keyboard::fallback(&event, &mut self.modifiers) {
            if !self.child.has_focus() {
                let start = self.tab_start();
                return self.scroll_from(target, ScrollOrigin::Press(start.as_ref()));
            }

            let mut update = self.child.handle_event(event);
            update.needs_redraw |= self.flush_pending_scroll_to_focus();
            return keyboard::finish(update, target, |request| self.apply_scroll_request(request));
        }

        match event {
            Event::FileDrop(drop) => {
                if !self.scroll.is_dragging()
                    && !self
                        .layout
                        .is_some_and(|layout| layout.scrollbar_track_contains(drop.position))
                    && self.rect.contains(drop.position)
                {
                    self.child
                        .handle_event(Event::FileDrop(drop.clipped(self.rect)))
                } else {
                    Update::none()
                }
            }
            Event::TextDrop(drop) => {
                let point = drop.position();
                if self.rect.contains(point)
                    && !self.scroll.is_dragging()
                    && !self
                        .layout
                        .is_some_and(|layout| layout.scrollbar_track_contains(point))
                {
                    self.child.handle_event(event)
                } else {
                    Update::none()
                }
            }
            Event::InspectLabel(hit) => {
                if self.contains_cursor_position(hit.position())
                    && !self.pointer_over_track()
                    && !self.scroll.is_dragging()
                {
                    self.child.handle_event(event)
                } else {
                    Update::none()
                }
            }
            Event::Frame {
                now,
                window,
                scroll,
            } => {
                // Introduce this viewport to the window's native scroll host,
                // then let nested viewports register one level deeper.
                self.scroll.bind_native(scroll);
                let glided = self.scroll.advance_glide(now);
                let mut update = self.handle_child_event(
                    Event::Frame {
                        now,
                        window,
                        scroll: scroll.child(),
                    },
                    FocusReveal::Keep,
                );
                update.needs_redraw |= glided;
                update
            }
            Event::CursorMoved { position, .. } | Event::PointerPosition { position } => {
                self.handle_pointer_position(event, position)
            }
            Event::Focused(false) | Event::WindowFocused(false) => {
                self.wheel_gesture.clear();
                let released =
                    matches!(event, Event::WindowFocused(false)) && self.scroll.end_drag();
                let mut update = self.handle_child_event(event, FocusReveal::Keep);
                update.needs_redraw |= released;
                update
            }
            Event::CursorLeft => {
                let was_highlighted = self.scrollbar_highlighted();
                self.cursor_in_bounds = false;
                let mut update = self.handle_child_event(event, FocusReveal::Keep);
                update.needs_redraw |= was_highlighted != self.scrollbar_highlighted();
                update
            }
            Event::MouseInput {
                state,
                button,
                position,
                ..
            } => self.handle_mouse_input(event, state, button, position),
            Event::MouseWheel {
                delta,
                phase,
                source,
            } => self.handle_mouse_wheel(event, delta, phase, source),

            Event::KeyboardInput(key_event)
                if key_event.state == ElementState::Pressed
                    && matches!(key_event.logical_key.as_ref(), Key::Named(NamedKey::Tab)) =>
            {
                self.handle_child_event(event, FocusReveal::Reveal)
            }

            Event::Edit {
                command: EditCommand::NextField { .. },
                ..
            } => self.handle_child_event(event, FocusReveal::Reveal),
            _ => self.handle_child_event(event, FocusReveal::Keep),
        }
    }

    fn append_accessibility(
        &self,
        builder: &mut AccessibilityBuilder,
        path: &mut Vec<usize>,
        nodes: &mut Vec<NodeId>,
    ) {
        let clip = self
            .layout
            .as_ref()
            .map_or(self.rect, |layout| layout.panel_rect());
        let first = nodes.len();
        builder.with_text_surface(PANEL.then_some(self.style.fill), clip, |b| {
            self.child.append_accessibility(b, path, nodes)
        });
        builder.clip_subtrees(&nodes[first..], self.paint_clip(clip));
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> Update<Message> {
        let mut update = self.child.handle_accessibility_action(path, request);

        if request.action == Action::Focus {
            self.request_scroll_to_focus();
        }

        update.needs_redraw |= self.flush_pending_scroll_to_focus();
        self.consume_scroll_request(&mut update);
        update
    }

    fn set_viewport(&mut self, viewport: Rect) {
        // While AppKit scrolls this panel, the content is painted up to the
        // panel's edges (its padding scrolls with it), so that is the area
        // where children's native views (text fields, switches) and the native
        // region's wheel routing apply. The retained path keeps publishing the
        // padded content area: children also use their viewport for selection
        // autoscroll and paging, which must stay as it was there.
        let native = self.scroll.is_native();
        let visible = self.layout.as_ref().map_or(viewport, |layout| {
            if native {
                layout.panel_rect()
            } else {
                layout.content_rect()
            }
        });
        let clip = geometry::clipped_rect(visible, viewport);
        // The native bar can sit in the gap reserved beside a fixed-width
        // sidebar. Its host intersects the full native frame with this parent.
        let mut region = visible;
        if let ViewportSizing::ExternalScrollbar { gap, .. } = self.sizing {
            region.right = self.rect.right + gap;
        }
        self.scroll
            .set_visible_clip(geometry::clipped_rect(region, viewport));
        self.child.set_viewport(clip);
    }

    fn captures_pointer(&self) -> bool {
        self.scroll.is_dragging() || self.child.captures_pointer()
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
        let changed = self.child.focus_first();

        if changed {
            self.request_scroll_to_focus();
        }

        changed || self.flush_pending_scroll_to_focus()
    }

    fn focus_last(&mut self) -> bool {
        let changed = self.child.focus_last();

        if changed {
            self.request_scroll_to_focus();
        }

        changed || self.flush_pending_scroll_to_focus()
    }

    fn advance_focus_within(&mut self, backwards: bool) -> bool {
        let changed = self.child.advance_focus_within(backwards);

        if changed {
            self.request_scroll_to_focus();
        }

        changed || self.flush_pending_scroll_to_focus()
    }

    fn should_dispatch_tab_to_focused_child(&self, backwards: bool) -> bool {
        self.child.should_dispatch_tab_to_focused_child(backwards)
    }

    fn frame_request(&self) -> FrameRequest {
        self.child
            .frame_request()
            .merge(self.scroll.frame_request())
    }

    fn measure(&mut self, fonts: &FontContext, available_width: f32) -> GuiResult<Measure> {
        let width = match self.sizing {
            ViewportSizing::Fill | ViewportSizing::Overlay { .. } => available_width,
            ViewportSizing::ExternalScrollbar { width, .. } => width,
        };

        let panel_rect = panel::panel_rect(Rect::from_xywh(0.0, 0.0, width, 0.0), &self.style);
        let content = if self.scroll.is_native() {
            geometry::inset_rect(panel_rect, self.style.content_padding)
        } else {
            panel::content_rect(panel_rect, &self.style, self.lane(panel_rect))
        };
        let child = self.child.measure(fonts, content.width())?;
        Ok(Measure {
            width,
            height: child.height
                + self.style.viewport_padding * 2.0
                + self.style.content_padding.top
                + self.style.content_padding.bottom,
        })
    }

    fn layout(&mut self, fonts: &FontContext, rect: Rect) -> GuiResult<()> {
        self.rect = rect;
        let panel_rect = panel::panel_rect(rect, &self.style);
        let (mut layout, frame, viewport) = if let Some(bars) = self.scroll.scrollbars() {
            let mut content = geometry::inset_rect(panel_rect, self.style.content_padding);
            let mut frame = content;
            // Let a native bar use the same trailing space as a retained
            // track before taking width away from the editor's controls.
            frame.right = match self.sizing {
                ViewportSizing::Fill => panel_rect.right.max(content.left),
                ViewportSizing::Overlay { .. } => content.right,
                ViewportSizing::ExternalScrollbar { gap, .. } => self.rect.right + gap,
            };
            let mut height = self.child.measure(fonts, content.width())?.height;
            // This is a vertically scrolling form. It wraps to fit a legacy
            // scrollbar but keeps its whole width under an overlay scrollbar.
            let viewport = bars.viewport(frame, (0.0, height));
            if viewport.right < content.right {
                content.right = viewport.right.max(content.left);
                height = self.child.measure(fonts, content.width())?.height;
            }
            (
                ScrollablePanelLayout::with_native_scrollbar(panel_rect, content, height),
                frame,
                viewport,
            )
        } else {
            let lane = self.lane(panel_rect);
            let content = panel::content_rect(panel_rect, &self.style, lane);
            let height = self.child.measure(fonts, content.width())?.height;
            (
                ScrollablePanelLayout::new(
                    panel_rect,
                    &self.style,
                    self.scroll.scroll_offset(),
                    height,
                    lane,
                ),
                content,
                content,
            )
        };
        let child_height = layout.total_content_height();

        self.scroll
            .sync_layout(frame, viewport, child_height, layout.max_scroll_offset());

        if layout.scrollbar.is_none() {
            self.scroll.end_drag();
        }
        self.layout = Some(layout);

        // An explicit restoration belongs to the new content and takes
        // precedence over a reveal queued by focus in the outgoing tree.
        let repositioned = if let Some(position) = &self.position
            && let Position::Requested(offset) = position.0.get()
        {
            self.pending_scroll_to_focus = false;
            self.scroll.set_scroll_offset(offset)
        } else {
            self.flush_pending_scroll_to_focus()
        };

        if repositioned {
            self.scroll
                .sync_layout(frame, viewport, child_height, layout.max_scroll_offset());
        }
        if let Some(bar) = &mut layout.scrollbar {
            bar.set_offset(self.scroll.scroll_offset());
        }

        let child_rect = Rect::from_xywh(
            layout.content_rect().left,
            layout.content_rect().top - self.scroll.scroll_offset(),
            layout.content_rect().width(),
            child_height,
        );

        self.child.layout(fonts, child_rect)?;
        self.scroll.did_layout();
        if let Some(position) = &self.position {
            position
                .0
                .set(Position::Displayed(self.scroll.scroll_offset()));
        }
        self.layout = Some(layout);
        Ok(())
    }

    fn draw(&mut self, canvas: &Canvas, fonts: &FontContext, caret_visible: bool) -> GuiResult<()> {
        if let Some(layout) = self.layout.as_ref() {
            let panel_rect = layout.panel_rect();
            if PANEL {
                panel::draw_background(canvas, &self.style, panel_rect);
            }
            let save_count = canvas.save();

            let clip_rect = self.paint_clip(panel_rect);
            canvas.clip_rect(clip_rect, false);
            let result = self.child.draw(canvas, fonts, caret_visible);
            canvas.restore_to_count(save_count);
            result?;

            if let Some(bar) = layout.scrollbar {
                bar.draw(canvas, &self.style, self.scrollbar_highlighted());
            }

            Ok(())
        } else {
            self.child.draw(canvas, fonts, caret_visible)
        }
    }

    fn ime_allowed(&self) -> bool {
        self.child.ime_allowed()
    }

    fn ime_cursor_area(&self) -> Option<ImeCursorArea> {
        self.child.ime_cursor_area()
    }

    fn contains_focused_text(&self, position: Point) -> bool {
        self.layout.as_ref().is_some_and(|layout| {
            layout.panel_rect().contains(position) && !layout.scrollbar_track_contains(position)
        }) && self.child.contains_focused_text(position)
    }

    fn editing(&self) -> Option<EditingContext> {
        self.child.editing()
    }

    fn focused_rect(&self) -> Option<Rect> {
        self.child.focused_rect()
    }

    fn cursor_icon(&self) -> CursorIcon {
        if self.cursor_in_bounds && !self.scroll.is_dragging() && !self.pointer_over_track() {
            self.child.cursor_icon()
        } else {
            CursorIcon::Default
        }
    }
}
