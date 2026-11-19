//! Table viewport pointer routing, scrollbar interaction and focused-child input.
//!
//! Geometry and layout remain with the viewport and scrollbar modules. Preserve
//! header/body message priority and flush focus visibility after each child
//! dispatch; synthetic pointer refreshes update hit regions without dragging.

use crate::{
    graphics::Point,
    input::{ElementState, MouseScrollDelta, ScrollSource, TouchPhase},
    platform::input::wheel,
    text_input::{EditCommand, Movement},
    widgets::{
        Event, SCROLL_LINE_DISTANCE, Update, containers::table_viewport::TableViewport,
        merge_updates,
    },
};

/// A table keeps the same child route as well as the same scroll owner. Moving
/// across the fixed header during a gesture must not redirect its tail to rows.
#[derive(Clone, Copy)]
pub(crate) enum WheelTarget {
    Outside,
    Chrome,
    Header,
    Body,
}

impl<Message, P> TableViewport<Message, P> {
    /// A native button carries its own position, even if no move preceded it.
    /// Refresh the hit regions without synthesizing a move during a drag.
    pub(crate) fn update_cursor_regions(&mut self, position: Point) -> bool {
        self.cursor_position = position;
        let cursor_in_bounds = self.contains_cursor(position);
        let cursor_in_header = self.contains_header_cursor(position);
        let cursor_in_viewport = self.contains_viewport_cursor(position);
        let bounds_changed = self.cursor_in_bounds != cursor_in_bounds
            || self.cursor_in_header != cursor_in_header
            || self.cursor_in_viewport != cursor_in_viewport;
        self.cursor_in_bounds = cursor_in_bounds;
        self.cursor_in_header = cursor_in_header;
        self.cursor_in_viewport = cursor_in_viewport;
        bounds_changed
    }

    pub(crate) fn handle_pointer_position(
        &mut self,
        event: Event<'_>,
        position: Point,
    ) -> Update<Message> {
        let bounds_changed = self.update_cursor_regions(position);

        if matches!(event, Event::CursorMoved { .. })
            && let Some(thumb_offset_x) = self.thumb_drag_offset_x
        {
            let Some(next_scroll_offset) =
                self.horizontal_scroll_offset_for_thumb_drag(position.x, thumb_offset_x)
            else {
                return Update::redraw_if(bounds_changed);
            };

            let next_scroll_offset = next_scroll_offset.clamp(0.0, self.max_scroll_offset_x);
            let changed = (next_scroll_offset - self.scroll_offset_x).abs() > f32::EPSILON;
            // The pointer owns the offset while it drags, also over a glide
            // that wheel input started during the drag.
            self.cancel_glides();
            self.scroll_offset_x = next_scroll_offset;
            return Update::redraw_if(changed || bounds_changed);
        }

        if matches!(event, Event::CursorMoved { .. })
            && let Some(thumb_offset_y) = self.thumb_drag_offset_y
        {
            let Some(next_scroll_offset) =
                self.vertical_scroll_offset_for_thumb_drag(position.y, thumb_offset_y)
            else {
                return Update::redraw_if(bounds_changed);
            };

            let next_scroll_offset = next_scroll_offset.clamp(0.0, self.max_scroll_offset_y);
            let changed = (next_scroll_offset - self.scroll_offset_y).abs() > f32::EPSILON;
            self.cancel_glides();
            self.scroll_offset_y = next_scroll_offset;
            return Update::redraw_if(changed || bounds_changed);
        }

        let physical_move = matches!(event, Event::CursorMoved { .. });
        let body_capture = physical_move && self.body.captures_pointer();
        let header_capture = physical_move && self.header.captures_pointer();

        if body_capture || (self.cursor_in_viewport && !header_capture) {
            let mut update = self.handle_body_event(event, false);

            if self.cursor_in_header {
                update.needs_redraw |= self
                    .handle_header_event(Event::CursorLeft, false)
                    .needs_redraw;
            }

            update.needs_redraw |= bounds_changed;
            update
        } else if self.cursor_in_header || header_capture {
            let mut update = self.handle_header_event(event, false);
            update.needs_redraw |= self
                .handle_body_event(Event::CursorLeft, false)
                .needs_redraw;
            update.needs_redraw |= bounds_changed;
            update
        } else {
            let mut update = Update::redraw_if(bounds_changed);

            if bounds_changed {
                update.needs_redraw |= self
                    .handle_body_event(Event::CursorLeft, false)
                    .needs_redraw;
                update.needs_redraw |= self
                    .handle_header_event(Event::CursorLeft, false)
                    .needs_redraw;
            }

            update
        }
    }

    pub(crate) fn handle_primary_button(
        &mut self,
        event: Event<'_>,
        state: ElementState,
    ) -> Update<Message> {
        match state {
            ElementState::Pressed => {
                if let Some(thumb_offset_y) = self.vertical_scrollbar_thumb_drag_offset() {
                    self.cancel_glides();
                    self.thumb_drag_offset_y = Some(thumb_offset_y);
                    return Update::redraw();
                }

                if let Some(thumb_offset_x) = self.horizontal_scrollbar_thumb_drag_offset() {
                    self.cancel_glides();
                    self.thumb_drag_offset_x = Some(thumb_offset_x);
                    return Update::redraw();
                }

                if self.vertical_scrollbar_track_contains() {
                    let next_scroll_offset =
                        self.vertical_scroll_offset_for_track_click().unwrap_or(0.0);
                    let next_scroll_offset =
                        next_scroll_offset.clamp(0.0, self.max_scroll_offset_y);
                    let changed = (next_scroll_offset - self.scroll_offset_y).abs() > f32::EPSILON;
                    self.cancel_glides();
                    self.scroll_offset_y = next_scroll_offset;
                    return Update::redraw_if(changed);
                }

                if self.horizontal_scrollbar_track_contains() {
                    let next_scroll_offset = self
                        .horizontal_scroll_offset_for_track_click()
                        .unwrap_or(0.0);
                    let next_scroll_offset =
                        next_scroll_offset.clamp(0.0, self.max_scroll_offset_x);
                    let changed = (next_scroll_offset - self.scroll_offset_x).abs() > f32::EPSILON;
                    self.cancel_glides();
                    self.scroll_offset_x = next_scroll_offset;
                    return Update::redraw_if(changed);
                }

                if self.cursor_in_viewport {
                    self.handle_body_event(event, true)
                } else if self.cursor_in_header {
                    self.handle_header_event(event, true)
                } else {
                    Update::none()
                }
            }
            ElementState::Released => {
                let was_dragging = self.thumb_drag_offset_x.take().is_some()
                    || self.thumb_drag_offset_y.take().is_some();

                if was_dragging {
                    Update::redraw()
                } else {
                    let mut update = self.handle_header_event(event.clone(), true);

                    // A captured document must receive its final release even
                    // outside the clip, or it would keep dragging indefinitely.
                    if self.cursor_in_viewport || self.body.captures_pointer() {
                        let body_update = self.handle_body_event(event, true);
                        update.needs_redraw |= body_update.needs_redraw;

                        if update.message.is_none() {
                            update.message = body_update.message;
                        }

                        update
                    } else {
                        update
                    }
                }
            }
        }
    }

    pub(crate) fn handle_context_button(
        &mut self,
        event: Event<'_>,
        position: Point,
    ) -> Update<Message> {
        // A scrolled row can be laid out under the fixed header. Only the
        // region visible at the press may open its menu and take focus.
        let (target, sibling, clip) = if self.contains_header_cursor(position) {
            (&mut self.header, &mut self.body, self.header_rect)
        } else if self.contains_viewport_cursor(position) {
            (&mut self.body, &mut self.header, self.content_rect)
        } else {
            return Update::none();
        };
        let mut update = target.handle_event(event.with_edit_viewport(clip));
        if target.has_focus() && sibling.has_focus() {
            update.needs_redraw |= sibling.clear_focus();
        }
        self.finish_child_update(update, false)
    }

    pub(crate) fn handle_wheel(
        &mut self,
        event: Event<'_>,
        delta: &MouseScrollDelta,
        phase: TouchPhase,
        source: ScrollSource,
    ) -> Update<Message> {
        let hit = if !self.cursor_in_bounds {
            WheelTarget::Outside
        } else if self.cursor_in_viewport {
            WheelTarget::Body
        } else if self.cursor_in_header {
            WheelTarget::Header
        } else {
            WheelTarget::Chrome
        };
        let target = self.wheel_gesture.route(phase, hit);

        let mut update = match target {
            // Cancellation must reach both routes, even outside the table.
            None => {
                return merge_updates([
                    self.handle_header_event(event.clone(), false),
                    self.handle_body_event(event, false),
                ]);
            }
            Some(WheelTarget::Outside) => return Update::none(),
            Some(WheelTarget::Body) => self.handle_body_event(event, false),
            Some(WheelTarget::Header) => self.handle_header_event(event, false),
            Some(WheelTarget::Chrome) => Update::none(),
        };

        if !self.wheel_gesture.claim(
            delta,
            self.max_scroll_offset_x,
            self.max_scroll_offset_y,
            &mut update,
        ) {
            return update;
        }

        // Whole notches glide on the following frames where the platform and
        // the motion preference allow it; everything else lands at once.
        let glide = match delta {
            MouseScrollDelta::LineDelta { lines: (x, y), .. }
                if self.style.wheel_glide && wheel::glides(delta, source) =>
            {
                Some((x, y))
            }
            _ => None,
        };
        let changed = if let Some((x, y)) = glide {
            let changed_x = self.glide_x.push(
                -x * SCROLL_LINE_DISTANCE,
                self.scroll_offset_x,
                self.max_scroll_offset_x,
            );
            let changed_y = self.glide_y.push(
                -y * SCROLL_LINE_DISTANCE,
                self.scroll_offset_y,
                self.max_scroll_offset_y,
            );
            changed_x || changed_y
        } else {
            self.cancel_glides();
            self.scroll_by_delta(delta)
        };

        update.needs_redraw |= changed;
        update
    }

    /// Scroll both axes by a wheel delta at once. Returns whether the
    /// visible offset changed.
    fn scroll_by_delta(&mut self, delta: &MouseScrollDelta) -> bool {
        let mut changed = false;

        match delta {
            MouseScrollDelta::LineDelta { lines: (x, y), .. } => {
                let next_scroll_y = (self.scroll_offset_y - y * SCROLL_LINE_DISTANCE)
                    .clamp(0.0, self.max_scroll_offset_y);
                changed |= (next_scroll_y - self.scroll_offset_y).abs() > f32::EPSILON;
                self.scroll_offset_y = next_scroll_y;

                let next_scroll_x = (self.scroll_offset_x - x * SCROLL_LINE_DISTANCE)
                    .clamp(0.0, self.max_scroll_offset_x);
                changed |= (next_scroll_x - self.scroll_offset_x).abs() > f32::EPSILON;
                self.scroll_offset_x = next_scroll_x;
            }
            MouseScrollDelta::PixelDelta(delta) => {
                let next_scroll_y =
                    (self.scroll_offset_y - delta.y as f32).clamp(0.0, self.max_scroll_offset_y);
                changed |= (next_scroll_y - self.scroll_offset_y).abs() > f32::EPSILON;
                self.scroll_offset_y = next_scroll_y;

                let next_scroll_x =
                    (self.scroll_offset_x - delta.x as f32).clamp(0.0, self.max_scroll_offset_x);
                changed |= (next_scroll_x - self.scroll_offset_x).abs() > f32::EPSILON;
                self.scroll_offset_x = next_scroll_x;
            }
        }

        changed
    }

    pub(crate) fn handle_focused_event(&mut self, event: Event<'_>) -> Update<Message> {
        // Scroll-only selectors and caret pages supply their own viewport
        // requests. Revealing the entire focused field would fight that request
        // for a tall editor, or move this table after a nested viewport consumed
        // it. Composition may also have refused the command altogether.
        let reveal_focus = !matches!(
            event,
            Event::Edit {
                command: EditCommand::Scroll(_),
                ..
            } | Event::Edit {
                command: EditCommand::Move {
                    movement: Movement::PageUp | Movement::PageDown,
                    ..
                },
                ..
            }
        );

        if self.header.has_focus() {
            self.handle_header_event(event, reveal_focus)
        } else if self.body.has_focus() {
            self.handle_body_event(event, reveal_focus)
        } else {
            Update::none()
        }
    }
}
