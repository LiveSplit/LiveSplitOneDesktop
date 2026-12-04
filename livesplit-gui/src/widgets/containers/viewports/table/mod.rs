//! Owns the table's two-axis viewport, fixed header and Widget routing contract.
//! Scrollbar geometry lives in the child module; row selection and editor commands
//! remain outside this panel. Callers keep both children on the UI thread and pass
//! their content width/style; focus visibility is flushed after dispatch and
//! layout, in that order, without introducing extra steady-state work.
//! Retained scrollbars use the supplied style. Fill, divider and border paint
//! use the caller's live color callback, independently of scrolling and focus.
//!
//! With native scrollers the header aligns to the tiled body's width. On the
//! retained path the scrollbars float over the header and body, which span
//! the table's full inner width. Reserving a lane beside the rows left a strip their
//! backgrounds never reached, also when no vertical scrollbar was shown, and
//! making that lane depend on the vertical scrollbar would let it change the
//! width and with it the horizontal overflow. Callers keep content that must
//! stay readable out of the vertical scrollbar's lane (the thumb width plus
//! its margin on both sides), while row backgrounds run under it.
//!
//! The horizontal scrollbar does get a lane of its own below the body: the
//! last row cannot extend under it, and the bar would otherwise cover that
//! row's bottom when scrolled to the end. The lane holds the bar with its
//! margin on both sides.

use crate::{
    AccessibilityBuilder, EditingContext, FontContext, FrameRequest, GuiResult,
    accesskit::{Action, ActionRequest, NodeId},
    context_menu_mouse_requested,
    graphics::{Canvas, Color, Paint, Point, Rect, drawing::draw_rect_stroke, paint},
    host::scroll::Binding,
    interaction::{
        events::{CursorIcon, ElementState, Key, ModifiersState, MouseButton, NamedKey},
        scroll::{Glide, Target},
    },
    widgets::{
        Event, Measure, PanelStyle, ScrollOrigin, ScrollRequest, TabStart, Update, Widget,
        containers::{
            layout::geometry,
            viewports::{
                FocusReveal, keyboard, scroll_state::scroll_request_offset, scrollbar::Direction,
                table::input::WheelTarget, wheel_gesture::WheelGesture,
            },
        },
    },
};
use std::{mem, time::Instant};

mod input;
mod scrollbar;

#[cfg(test)]
mod appearance_tests;
#[cfg(test)]
mod focus_tests;

const HORIZONTAL_SCROLL_CLIP_BLEED: f32 = 2.0;
const TABLE_SCROLL_BORDER_INSET: f32 = 1.0;

/// Live viewport paint roles, independent of captured scrollbar chrome.
#[derive(Clone, Copy)]
pub struct TableViewportColors {
    /// Body background, including unoccupied space below the rows.
    pub fill: Color,
    /// Outer border and the divider beneath the fixed header.
    pub border: Color,
}

#[derive(Clone, Copy, PartialEq)]
enum TablePart {
    Header,
    Body,
}

/// Two-axis table viewport with a vertically fixed, horizontally scrolling header.
/// Children own their content and focus; this wrapper translates their coordinates
/// and reveals focused cells without changing the children's accessible paths.
pub struct TableViewport<Message, P> {
    style: PanelStyle,
    content_width: f32,
    header_height: f32,
    child_width: f32,
    child_height: f32,
    header: Box<dyn Widget<Message>>,
    body: Box<dyn Widget<Message>>,
    // Only the visible header or body receives a primary press. The other can
    // retain an older starting point, even when both occupy the same geometry.
    last_press: keyboard::Press<TablePart>,
    wheel_gesture: WheelGesture<WheelTarget>,
    modifiers: ModifiersState,
    // The window's native scroll region for both axes, where there is one.
    native: Binding,
    // Wheel and keyboard input share the glide on each axis (see
    // `scroll::Glide`). Explicit moves cancel both through `cancel_glides`.
    glide_x: Glide,
    glide_y: Glide,
    scroll_offset_x: f32,
    scroll_offset_y: f32,
    // Retained body/caret coordinates use the last successful layout's origin,
    // even when queued input has already advanced the logical scroll offset.
    layout_scroll_offset_y: f32,
    max_scroll_offset_x: f32,
    max_scroll_offset_y: f32,
    thumb_drag: Option<(Direction, f32)>,
    rect: Rect,
    inner_rect: Rect,
    header_rect: Rect,
    content_rect: Rect,
    cursor_position: Point,
    cursor_in_bounds: bool,
    cursor_in_header: bool,
    cursor_in_viewport: bool,
    pending_scroll_to_focus: bool,
    // The caller owns live paint policy; the concrete callback is stored inline
    // and sampled once per draw, without allocating or requesting frames.
    colors: P,
}

impl<Message, P> TableViewport<Message, P> {
    /// Retain the header/body on the UI thread with a shared logical content width.
    ///
    /// The header's measured height stays fixed above the independently scrolling
    /// body. Scrollbar geometry/colors are captured from `style`; `colors` supplies
    /// live fill/border paint once per draw and must not reenter these children.
    /// The callback does not schedule redraws: the owner invalidates changed paint.
    pub fn new<H, B>(style: PanelStyle, content_width: f32, header: H, body: B, colors: P) -> Self
    where
        H: Widget<Message> + 'static,
        B: Widget<Message> + 'static,
    {
        Self {
            style,
            content_width,
            header_height: 0.0,
            child_width: 0.0,
            child_height: 0.0,
            header: Box::new(header),
            body: Box::new(body),
            last_press: keyboard::Press::Outside,
            wheel_gesture: WheelGesture::default(),
            modifiers: ModifiersState::empty(),
            native: Binding::new(),
            glide_x: Glide::default(),
            glide_y: Glide::default(),
            scroll_offset_x: 0.0,
            scroll_offset_y: 0.0,
            layout_scroll_offset_y: 0.0,
            max_scroll_offset_x: 0.0,
            max_scroll_offset_y: 0.0,
            thumb_drag: None,
            rect: Rect::new_empty(),
            inner_rect: Rect::new_empty(),
            header_rect: Rect::new_empty(),
            content_rect: Rect::new_empty(),
            cursor_position: Point::new(0.0, 0.0),
            cursor_in_bounds: false,
            cursor_in_header: false,
            cursor_in_viewport: false,
            pending_scroll_to_focus: false,
            colors,
        }
    }

    /// The row backgrounds and native scroll region fill the body. Cell paint,
    /// native text fields, input and focus reveal share the unobscured portion,
    /// including while horizontally panning a column past the vertical bar.
    fn visible_cells_rect(&self) -> Rect {
        if self.native.is_native() || self.max_scroll_offset_y <= f32::EPSILON {
            return self.content_rect;
        }

        let lane = self.style.scrollbar_lane_width();
        let mut rect = self.content_rect;
        rect.right = (rect.right - lane).max(rect.left);
        rect
    }

    fn sync_scroll_to_focused_area(&mut self) -> bool {
        let (focused_rect, viewport) = if let Some(focused_rect) = self.body.focused_rect() {
            (focused_rect, self.visible_cells_rect())
        } else if let Some(focused_rect) = self.header.focused_rect() {
            (focused_rect, self.header_rect)
        } else if let Some(area) = self.body.ime_cursor_area() {
            (
                Rect::from_xywh(area.position.x, area.position.y, area.size.0, area.size.1),
                self.visible_cells_rect(),
            )
        } else if let Some(area) = self.header.ime_cursor_area() {
            (
                Rect::from_xywh(area.position.x, area.position.y, area.size.0, area.size.1),
                self.header_rect,
            )
        } else {
            return false;
        };

        let next_scroll_offset_x = self.scroll_offset_x
            + reveal_delta(
                (focused_rect.left, focused_rect.right),
                (viewport.left, viewport.right),
            );
        let next_scroll_offset_x = next_scroll_offset_x.clamp(0.0, self.max_scroll_offset_x);

        let next_scroll_offset_y = self.scroll_offset_y
            + reveal_delta(
                (focused_rect.top, focused_rect.bottom),
                (viewport.top, viewport.bottom),
            );
        let next_scroll_offset_y = next_scroll_offset_y.clamp(0.0, self.max_scroll_offset_y);

        let changed_x = (next_scroll_offset_x - self.scroll_offset_x).abs() > f32::EPSILON;
        let changed_y = (next_scroll_offset_y - self.scroll_offset_y).abs() > f32::EPSILON;
        self.scroll_offset_x = next_scroll_offset_x;
        self.scroll_offset_y = next_scroll_offset_y;
        // Revealing focus is an explicit move, also when the focused cell is
        // already visible: a glide must not carry it out of view afterwards.
        self.cancel_glides();
        changed_x || changed_y
    }

    /// Stop any scroll animation where the content is. Explicit moves (scrollbar
    /// drags and clicks, caret or focus reveal) call this so a glide
    /// cannot carry the content away from where they put it.
    pub(crate) fn cancel_glides(&mut self) {
        self.glide_x.cancel();
        self.glide_y.cancel();
    }

    /// Advance both scroll axes to the frame at `now`. Returns whether the
    /// visible offset changed.
    fn advance_glides(&mut self, now: Instant) -> bool {
        let mut changed = false;
        if let Some(next) =
            self.glide_x
                .advance(now, self.scroll_offset_x, self.max_scroll_offset_x)
        {
            changed |= (next - self.scroll_offset_x).abs() > f32::EPSILON;
            self.scroll_offset_x = next;
        }
        if let Some(next) =
            self.glide_y
                .advance(now, self.scroll_offset_y, self.max_scroll_offset_y)
        {
            changed |= (next - self.scroll_offset_y).abs() > f32::EPSILON;
            self.scroll_offset_y = next;
        }
        changed
    }

    fn request_scroll_to_focus(&mut self) {
        self.pending_scroll_to_focus = true;
    }

    fn flush_pending_scroll_to_focus(&mut self) -> bool {
        if !self.pending_scroll_to_focus {
            return false;
        }

        let changed = self.sync_scroll_to_focused_area();

        if self.child_width > 0.0 || self.child_height > 0.0 {
            self.pending_scroll_to_focus = false;
        }

        changed
    }

    fn handle_header_event(&mut self, event: Event<'_>, reveal: FocusReveal) -> Update<Message> {
        let update = self
            .header
            .handle_event(event.with_edit_viewport(self.header_rect));
        self.finish_child_update(update, reveal)
    }

    fn finish_child_update(
        &mut self,
        mut update: Update<Message>,
        reveal: FocusReveal,
    ) -> Update<Message> {
        if reveal == FocusReveal::Reveal {
            self.request_scroll_to_focus();
        }

        update.needs_redraw |= self.flush_pending_scroll_to_focus();
        self.consume_scroll_request(&mut update);
        update
    }

    /// Apply a child's explicit scroll request (a reveal, a page) here, at
    /// the nearest viewport, so that no outer viewport acts on it too.
    /// Keyboard and pointer events and accessibility actions both deliver
    /// such requests: an assistive technology selecting text out of view
    /// expects it revealed.
    fn consume_scroll_request(&mut self, update: &mut Update<Message>) {
        if let Some(request) = update.scroll_request.take() {
            update.needs_redraw |= self.apply_scroll_request(request);
        }
    }

    fn press_start(&self) -> Option<TabStart> {
        match self.last_press.content()? {
            TablePart::Header => self.header.tab_start(),
            TablePart::Body => self.body.tab_start(),
        }
    }

    fn scroll_from(&mut self, target: Target, origin: ScrollOrigin<'_>) -> Update<Message> {
        let Some(child) = self
            .last_press
            .route(target, origin, |part, event| match part {
                TablePart::Header => self.header.handle_event(event),
                TablePart::Body => self.body.handle_event(event),
            })
        else {
            return Update::none();
        };
        keyboard::finish(child, target, |request| self.apply_scroll_request(request))
    }

    fn apply_scroll_request(&mut self, request: ScrollRequest) -> bool {
        let (glide, offset, max) = if request.is_horizontal() {
            (
                &mut self.glide_x,
                &mut self.scroll_offset_x,
                self.max_scroll_offset_x,
            )
        } else {
            (
                &mut self.glide_y,
                &mut self.scroll_offset_y,
                self.max_scroll_offset_y,
            )
        };
        if self.style.keyboard_glide
            && let ScrollRequest::To(target) = request
        {
            return glide.keyboard(target, *offset, max, self.content_rect.height());
        }

        // A caret reveal uses the last completed layout and interrupts any
        // motion that might otherwise take the caret back out of view.
        let next = scroll_request_offset(
            request,
            *offset,
            max,
            self.content_rect,
            self.layout_scroll_offset_y,
        );
        let changed = (next - *offset).abs() > f32::EPSILON;
        *offset = next;
        self.cancel_glides();
        changed
    }

    fn handle_body_event(&mut self, event: Event<'_>, reveal: FocusReveal) -> Update<Message> {
        let clip = self.visible_cells_rect();
        let update = self.body.handle_event(event.with_edit_viewport(clip));
        self.finish_child_update(update, reveal)
    }

    /// The fixed header sits outside the native scroll view; AppKit tiles its
    /// two scrollers together within the remaining body frame.
    fn body_frame(&self) -> Rect {
        Rect::from_xywh(
            self.inner_rect.left,
            self.inner_rect.top + self.header_height,
            self.inner_rect.width(),
            (self.inner_rect.height() - self.header_height).max(0.0),
        )
    }

    fn measure_children(&mut self, fonts: &FontContext, width: f32) -> GuiResult<()> {
        self.child_width = width;
        self.header_height = self.header.measure(fonts, width)?.height;
        self.child_height = self.body.measure(fonts, width)?.height;
        Ok(())
    }

    /// Adopt the native clip's offset (which may be elastic) or clamp the
    /// retained offsets to the current overflow.
    fn sync_scroll_layout(&mut self) {
        let current = Point::new(self.scroll_offset_x, self.scroll_offset_y);
        let frame = self.body_frame();
        if let Some(origin) = self.native.synchronize(
            frame,
            self.content_rect,
            (self.child_width, self.child_height),
            current,
        ) {
            self.scroll_offset_x = origin.x;
            self.scroll_offset_y = origin.y;
        } else {
            self.scroll_offset_x = self.scroll_offset_x.clamp(0.0, self.max_scroll_offset_x);
            self.scroll_offset_y = self.scroll_offset_y.clamp(0.0, self.max_scroll_offset_y);
        }
    }
}

impl<Message, P: Fn() -> TableViewportColors> Widget<Message> for TableViewport<Message, P> {
    fn handle_event(&mut self, event: Event<'_>) -> Update<Message> {
        if let Event::Scroll { target, origin } = event {
            return self.scroll_from(target, origin);
        }
        if let Some(target) = keyboard::fallback(&event, &mut self.modifiers) {
            return self.handle_scroll_key(event, target);
        }

        // Introduce the table to the window's native scroll host; its body
        // registers nested viewports one level deeper. Wheel glides advance
        // on the same frame, before layout places the content.
        let mut needs_redraw = false;
        let event = if let Event::Frame {
            now,
            window,
            scroll,
        } = event
        {
            self.native.bind(scroll);
            needs_redraw = self.advance_glides(now);
            Event::Frame {
                now,
                window,
                scroll: scroll.child(),
            }
        } else {
            event
        };
        let mut update = match event {
            Event::FileDrop(drop) => {
                if self.thumb_drag.is_some() || self.scrollbar_at(drop.position).is_some() {
                    return Update::none();
                }
                if self.header_rect.contains(drop.position) {
                    self.handle_header_event(
                        Event::FileDrop(drop.clipped(self.header_rect)),
                        FocusReveal::Keep,
                    )
                } else if self.visible_cells_rect().contains(drop.position) {
                    self.handle_body_event(
                        Event::FileDrop(drop.clipped(self.visible_cells_rect())),
                        FocusReveal::Keep,
                    )
                } else {
                    Update::none()
                }
            }
            Event::TextDrop(drop) if self.thumb_drag.is_none() => {
                let point = drop.position();
                let header = self.header_rect.contains(point);
                let mut update = if header {
                    self.handle_header_event(event, FocusReveal::Keep)
                } else if self.visible_cells_rect().contains(point)
                    && self.scrollbar_at(point).is_none()
                {
                    self.handle_body_event(event, FocusReveal::Keep)
                } else {
                    return Update::none();
                };
                if drop.is_insertion() && drop.accepted() {
                    let sibling = if header {
                        &mut self.body
                    } else {
                        &mut self.header
                    };
                    if sibling.has_focus() {
                        update.needs_redraw |= sibling.clear_focus();
                    }
                }
                update
            }
            Event::TextDrop(_) => Update::none(),
            Event::InspectLabel(_) if self.thumb_drag.is_some() => Update::none(),
            Event::InspectLabel(hit) if self.header_rect.contains(hit.position()) => {
                self.header.handle_event(event)
            }
            Event::InspectLabel(hit)
                if self.visible_cells_rect().contains(hit.position())
                    && self.scrollbar_at(hit.position()).is_none() =>
            {
                self.body.handle_event(event)
            }
            Event::InspectLabel(_) => Update::none(),
            Event::CursorMoved { position, .. } | Event::PointerPosition { position } => {
                self.handle_pointer_position(event, position)
            }
            Event::CursorLeft => {
                let old_bar = self.highlighted_bar();
                self.cursor_in_bounds = false;
                self.cursor_in_header = false;
                self.cursor_in_viewport = false;
                let mut update = self.handle_header_event(event.clone(), FocusReveal::Keep);
                update.needs_redraw |= self
                    .handle_body_event(event, FocusReveal::Keep)
                    .needs_redraw;
                update.needs_redraw |= old_bar != self.highlighted_bar();
                update
            }

            Event::MouseInput {
                state,
                button: MouseButton::Left,
                position,
                ..
            } => {
                let changed = position.is_some_and(|position| self.update_cursor_regions(position));
                let mut update = self.handle_primary_button(event, state);
                update.needs_redraw |= changed;
                update
            }
            Event::MouseInput {
                state,
                button,
                position,
                ..
            } if context_menu_mouse_requested(state, button) => {
                self.handle_context_button(event, position.unwrap_or(self.cursor_position))
            }
            Event::MouseWheel {
                delta,
                phase,
                source,
            } => self.handle_wheel(event, delta, phase, source),
            Event::KeyboardInput(key_event)
                if key_event.state == ElementState::Pressed
                    && matches!(
                        key_event.logical_key.as_ref(),
                        Key::Named(NamedKey::Tab)
                            | Key::Named(NamedKey::ArrowUp)
                            | Key::Named(NamedKey::ArrowDown)
                    ) =>
            {
                // The segment table moves focus vertically with the arrow keys
                // inside the body widget itself. From the scroll panel's point
                // of view that looks like an ordinary keyboard event, so we
                // need to opt those keys into the same "keep the newly focused
                // cell visible" path that Tab already uses.
                self.handle_focused_event(event)
            }

            Event::Edit { .. } | Event::ContextMenu { .. } => self.handle_focused_event(event),
            _ => {
                if matches!(event, Event::WindowFocused(false)) {
                    needs_redraw |= self.thumb_drag.take().is_some();
                }
                if matches!(event, Event::Focused(false) | Event::WindowFocused(false)) {
                    self.wheel_gesture.clear();
                }

                let mut update = self.handle_header_event(event.clone(), FocusReveal::Keep);
                let body_update = self.handle_body_event(event, FocusReveal::Keep);
                update.needs_redraw |= body_update.needs_redraw;

                if update.message.is_none() {
                    update.message = body_update.message;
                }

                update
            }
        };
        update.needs_redraw |= needs_redraw;
        update
    }

    fn append_accessibility(
        &self,
        builder: &mut AccessibilityBuilder,
        path: &mut Vec<usize>,
        nodes: &mut Vec<NodeId>,
    ) {
        // Header controls and body cells are separate focus groups. Prefix both
        // paths so a comparison header cannot alias the first editable row.
        path.push(0);
        let fill = Some((self.colors)().fill);
        builder.with_text_surface(fill, self.header_rect, |b| {
            self.header.append_accessibility(b, path, nodes)
        });
        path.pop();
        path.push(1);
        builder.with_text_surface(fill, self.content_rect, |b| {
            self.body.append_accessibility(b, path, nodes)
        });
        path.pop();
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> Update<Message> {
        let Some((&group, rest)) = path.split_first() else {
            return Update::none();
        };

        // Region focus alone cannot tell whether this action moved focus. A
        // model edit or stale route must not reveal an old focused cell that
        // the user has deliberately scrolled away from. Copy only geometry;
        // these action-time queries create no editing lease or frame storage.
        let previous_focus = self.focused_rect();
        let (target, sibling) = match group {
            0 => (&mut self.header, &mut self.body),
            1 => (&mut self.body, &mut self.header),
            _ => return Update::none(),
        };

        let target_had_focus = target.has_focus();
        let mut update = target.handle_accessibility_action(rest, request);

        // Inline editor actions can acquire focus through Click rather than
        // Focus. Reconcile the two regions after dispatch so the old editor's
        // lease cannot survive and intercept keyboard or IME input. A button
        // that remains unfocused must leave the current editing target intact.
        if target.has_focus() {
            // An already unfocused region can still own hover help or blur
            // hooks; an unrelated accessibility edit is not a focus loss.
            if sibling.has_focus() {
                update.needs_redraw |= sibling.clear_focus();
            }

            if request.action == Action::Focus
                || !target_had_focus
                || target.focused_rect() != previous_focus
            {
                self.request_scroll_to_focus();
                update.needs_redraw |= self.flush_pending_scroll_to_focus();
            }
        }

        self.consume_scroll_request(&mut update);
        update
    }

    fn set_viewport(&mut self, viewport: Rect) {
        self.header
            .set_viewport(geometry::clipped_rect(self.header_rect, viewport));
        self.native
            .set_clip(geometry::clipped_rect(self.body_frame(), viewport));
        self.body
            .set_viewport(geometry::clipped_rect(self.visible_cells_rect(), viewport));
    }

    fn captures_pointer(&self) -> bool {
        self.thumb_drag.is_some() || self.header.captures_pointer() || self.body.captures_pointer()
    }

    fn tab_start(&self) -> Option<TabStart> {
        self.press_start()
    }

    fn has_focus(&self) -> bool {
        self.header.has_focus() || self.body.has_focus()
    }

    fn clear_focus(&mut self) -> bool {
        self.last_press = keyboard::Press::Outside;
        self.header.clear_focus() | self.body.clear_focus()
    }

    fn focus_first(&mut self) -> bool {
        self.last_press = keyboard::Press::Outside;
        let changed = self.header.focus_first() || self.body.focus_first();

        if changed {
            self.request_scroll_to_focus();
        }

        changed || self.flush_pending_scroll_to_focus()
    }

    fn focus_last(&mut self) -> bool {
        self.last_press = keyboard::Press::Outside;
        let changed = self.body.focus_last() || self.header.focus_last();

        if changed {
            self.request_scroll_to_focus();
        }

        changed || self.flush_pending_scroll_to_focus()
    }

    fn advance_focus_within(&mut self, backwards: bool) -> bool {
        // Traverse the current group before crossing the fixed header/body
        // boundary. Dispatching Tab to both would create two focused controls.
        let start = mem::take(&mut self.last_press).content();
        let group = if self.header.has_focus() {
            Some(TablePart::Header)
        } else if self.body.has_focus() {
            Some(TablePart::Body)
        } else {
            start
        };
        let changed = match group {
            Some(TablePart::Header) => {
                self.header.advance_focus_within(backwards)
                    || (!backwards && self.body.focus_first())
            }
            Some(TablePart::Body) => {
                self.body.advance_focus_within(backwards) || (backwards && self.header.focus_last())
            }
            None if backwards => self.focus_last(),
            None => self.focus_first(),
        };

        if changed {
            self.request_scroll_to_focus();
        }

        changed || self.flush_pending_scroll_to_focus()
    }

    fn frame_request(&self) -> FrameRequest {
        self.header
            .frame_request()
            .merge(self.body.frame_request())
            .merge(self.native.frame_request())
            .merge(FrameRequest::new(
                self.glide_x.is_active() || self.glide_y.is_active(),
                None,
            ))
    }

    fn measure(&mut self, fonts: &FontContext, available_width: f32) -> GuiResult<Measure> {
        let child_width = self
            .content_width
            .max((available_width - TABLE_SCROLL_BORDER_INSET * 2.0).max(0.0));
        let header = self.header.measure(fonts, child_width)?;
        let body = self.body.measure(fonts, child_width)?;
        Ok(Measure {
            width: available_width,
            height: header.height + body.height,
        })
    }

    fn layout(&mut self, fonts: &FontContext, rect: Rect) -> GuiResult<()> {
        self.rect = rect;

        self.inner_rect = Rect::from_xywh(
            rect.left + TABLE_SCROLL_BORDER_INSET,
            rect.top + TABLE_SCROLL_BORDER_INSET,
            (rect.width() - TABLE_SCROLL_BORDER_INSET * 2.0).max(0.0),
            (rect.height() - TABLE_SCROLL_BORDER_INSET * 2.0).max(0.0),
        );

        // Measure at the full width first to find out whether there is overflow.
        let base_content_width = self.inner_rect.width();
        self.measure_children(fonts, self.content_width.max(base_content_width))?;

        self.content_rect = if let Some(bars) = self.native.scrollbars() {
            let viewport =
                bars.viewport(self.body_frame(), (self.content_width, self.child_height));
            let width = self.content_width.max(viewport.width());
            if self.child_width != width {
                // A legacy vertical bar can narrow flexible columns and wrap
                // their text. Use the remeasured header/body for the final tile.
                self.measure_children(fonts, width)?;
                bars.viewport(self.body_frame(), (self.content_width, self.child_height))
            } else {
                viewport
            }
        } else {
            let mut viewport = self.body_frame();
            if self.child_width > base_content_width {
                viewport.bottom =
                    (viewport.bottom - self.style.scrollbar_lane_width()).max(viewport.top);
            }
            viewport
        };

        self.header_rect = Rect::from_xywh(
            self.inner_rect.left,
            self.inner_rect.top,
            self.content_rect.width(),
            self.header_height,
        );

        self.max_scroll_offset_x = (self.child_width - self.content_rect.width()).max(0.0);
        self.max_scroll_offset_y = (self.child_height - self.content_rect.height()).max(0.0);
        if self
            .thumb_drag
            .is_some_and(|(axis, _)| self.scrollbar(axis).is_none())
        {
            self.thumb_drag = None;
        }
        self.sync_scroll_layout();

        self.header.layout(
            fonts,
            Rect::from_xywh(
                self.header_rect.left - self.scroll_offset_x,
                self.header_rect.top,
                self.child_width,
                self.header_height,
            ),
        )?;

        self.body.layout(
            fonts,
            Rect::from_xywh(
                self.content_rect.left - self.scroll_offset_x,
                self.content_rect.top - self.scroll_offset_y,
                self.child_width,
                self.child_height,
            ),
        )?;

        if self.flush_pending_scroll_to_focus() {
            self.sync_scroll_layout();
            self.header.layout(
                fonts,
                Rect::from_xywh(
                    self.header_rect.left - self.scroll_offset_x,
                    self.header_rect.top,
                    self.child_width,
                    self.header_height,
                ),
            )?;

            self.body.layout(
                fonts,
                Rect::from_xywh(
                    self.content_rect.left - self.scroll_offset_x,
                    self.content_rect.top - self.scroll_offset_y,
                    self.child_width,
                    self.child_height,
                ),
            )?;
        }

        self.layout_scroll_offset_y = self.scroll_offset_y;
        Ok(())
    }

    fn draw(&mut self, canvas: &Canvas, fonts: &FontContext, caret_visible: bool) -> GuiResult<()> {
        // These three roles are live; scrollbar chrome deliberately stays in the
        // captured PanelStyle. One read adds no allocation or frame request.
        let colors = (self.colors)();
        let mut fill = Paint::default();
        fill.set_anti_alias(true);
        fill.set_color(colors.fill);
        canvas.draw_rect(self.rect, &fill);

        let header_save_count = canvas.save();

        // Header outlines may reach a little above and below the header, but
        // never past the table, away from the surrounding layout.
        let header_clip_rect = Rect::new(
            self.header_rect.left,
            (self.header_rect.top - HORIZONTAL_SCROLL_CLIP_BLEED).max(self.rect.top),
            self.header_rect.right,
            (self.header_rect.bottom + HORIZONTAL_SCROLL_CLIP_BLEED).min(self.rect.bottom),
        );

        canvas.clip_rect(header_clip_rect, false);
        let header_draw_result = self.header.draw(canvas, fonts, caret_visible);
        canvas.restore_to_count(header_save_count);
        header_draw_result?;

        let save_count = canvas.save();

        // Extending the clip vertically exposes the next row below the
        // viewport and can paint into the footer, and AppKit's elastic
        // overscroll moves the rows past every edge, so the body clips to
        // the content exactly.
        canvas.clip_rect(self.content_rect, false);
        let draw_result = self.body.draw(canvas, fonts, caret_visible);
        canvas.restore_to_count(save_count);
        draw_result?;

        let mut header_divider = Paint::default();
        header_divider.set_anti_alias(true);
        header_divider.set_color(colors.border);
        header_divider.set_stroke_width(1.0);

        canvas.draw_line(
            Point::new(self.inner_rect.left, self.header_rect.bottom - 0.5),
            Point::new(self.inner_rect.right, self.header_rect.bottom - 0.5),
            &header_divider,
        );

        let highlighted = self.highlighted_bar();
        for direction in [Direction::Horizontal, Direction::Vertical] {
            if let Some(bar) = self.scrollbar(direction) {
                bar.draw(canvas, &self.style, highlighted == Some(direction));
            }
        }

        let mut border = Paint::default();
        border.set_anti_alias(true);
        border.set_style(paint::Style::Stroke);
        border.set_stroke_width(1.0);
        border.set_color(colors.border);
        draw_rect_stroke(canvas, self.rect, 1.0, &border);
        Ok(())
    }

    fn ime_allowed(&self) -> bool {
        self.header.ime_allowed() || self.body.ime_allowed()
    }

    fn ime_cursor_area(&self) -> Option<crate::ImeCursorArea> {
        self.body
            .ime_cursor_area()
            .or_else(|| self.header.ime_cursor_area())
    }

    fn contains_focused_text(&self, position: Point) -> bool {
        (self.contains_viewport_cursor(position) && self.body.contains_focused_text(position))
            || (self.contains_header_cursor(position)
                && self.header.contains_focused_text(position))
    }

    fn editing(&self) -> Option<EditingContext> {
        self.body.editing().or_else(|| self.header.editing())
    }

    fn focused_rect(&self) -> Option<Rect> {
        self.body
            .focused_rect()
            .or_else(|| self.header.focused_rect())
    }

    fn cursor_icon(&self) -> CursorIcon {
        if self.cursor_in_viewport {
            self.body.cursor_icon()
        } else if self.cursor_in_header {
            self.header.cursor_icon()
        } else {
            CursorIcon::Default
        }
    }
}

/// How far to scroll along one axis so the focused span `(start, end)` shows
/// within the visible span `(start, end)`: not at all when it already shows,
/// just far enough to show it otherwise. A span longer than the visible one
/// cannot show whole; it is aligned at its leading edge. Moving it only far
/// enough would show its trailing edge, and the next reveal, seeing its
/// leading edge cut off, would move it back, so repeated reveals would jump
/// between the two.
fn reveal_delta(focused: (f32, f32), visible: (f32, f32)) -> f32 {
    let (start, end) = focused;
    let (visible_start, visible_end) = visible;

    if end - start > visible_end - visible_start || start < visible_start {
        start - visible_start
    } else if end > visible_end {
        end - visible_end
    } else {
        0.0
    }
}
