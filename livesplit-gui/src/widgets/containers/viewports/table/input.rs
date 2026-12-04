//! Table viewport pointer routing, scrollbar interaction and focused-child input.
//!
//! Geometry and layout remain with the viewport and scrollbar modules. Preserve
//! header/body message priority and flush focus visibility after each child
//! dispatch; synthetic pointer refreshes update hit regions without dragging.

use crate::{
    FileDrop, TextDrop,
    graphics::Point,
    interaction::{
        events::{ElementState, MouseScrollDelta, ScrollSource, TouchPhase},
        scroll::{Target, wheel},
    },
    text::editor::{EditCommand, Movement},
    widgets::{
        Event, SCROLL_LINE_DISTANCE, ScrollOrigin, Update,
        containers::viewports::{
            FocusReveal, keyboard,
            scrollbar::{Direction, Press},
            table::{TablePart, TableViewport},
        },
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
    /// Offer a dragged file to the header or the visible body cells under
    /// it, clipped to that part. The scrollbars and a thumb drag take none.
    pub(crate) fn handle_file_drop(&mut self, drop: FileDrop<'_>) -> Update<Message> {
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

    /// Offer dragged text to the header or the visible body cells under it.
    /// When a field in one part accepts an insertion, the other part gives up
    /// its focus, so the table never shows two focused fields.
    pub(crate) fn handle_text_drop(&mut self, drop: TextDrop<'_>) -> Update<Message> {
        if self.thumb_drag.is_some() {
            return Update::none();
        }

        let point = drop.position();
        let header = self.header_rect.contains(point);
        let mut update = if header {
            self.handle_header_event(Event::TextDrop(drop), FocusReveal::Keep)
        } else if self.visible_cells_rect().contains(point) && self.scrollbar_at(point).is_none() {
            self.handle_body_event(Event::TextDrop(drop), FocusReveal::Keep)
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

    /// A native button carries its own position, even if no move preceded it.
    /// Refresh the hit regions without synthesizing a move during a drag.
    pub(crate) fn update_cursor_regions(&mut self, position: Point) -> bool {
        let old_bar = self.highlighted_bar();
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
        bounds_changed || old_bar != self.highlighted_bar()
    }

    pub(crate) fn handle_pointer_position(
        &mut self,
        event: Event<'_>,
        position: Point,
    ) -> Update<Message> {
        let bounds_changed = self.update_cursor_regions(position);

        if let Some((direction, grab)) = self.thumb_drag {
            let mut changed = bounds_changed;
            // Passive pointer refreshes may repaint hover, but only physical
            // movement takes the offset away from a wheel glide.
            if matches!(event, Event::CursorMoved { .. })
                && let Some(bar) = self.scrollbar(direction)
            {
                changed |= self.set_thumb_offset(
                    direction,
                    bar.offset_for_drag(direction.coordinate(position), grab),
                );
            }
            return Update::redraw_if(changed);
        }

        let physical_move = matches!(event, Event::CursorMoved { .. });
        let body_capture = physical_move && self.body.captures_pointer();
        let header_capture = physical_move && self.header.captures_pointer();

        if body_capture || (self.cursor_in_viewport && !header_capture) {
            let mut update = self.handle_body_event(event, FocusReveal::Keep);

            if self.cursor_in_header {
                update.needs_redraw |= self
                    .handle_header_event(Event::CursorLeft, FocusReveal::Keep)
                    .needs_redraw;
            }

            update.needs_redraw |= bounds_changed;
            update
        } else if self.cursor_in_header || header_capture {
            let mut update = self.handle_header_event(event, FocusReveal::Keep);
            update.needs_redraw |= self
                .handle_body_event(Event::CursorLeft, FocusReveal::Keep)
                .needs_redraw;
            update.needs_redraw |= bounds_changed;
            update
        } else {
            let mut update = Update::redraw_if(bounds_changed);

            if bounds_changed {
                update.needs_redraw |= self
                    .handle_body_event(Event::CursorLeft, FocusReveal::Keep)
                    .needs_redraw;
                update.needs_redraw |= self
                    .handle_header_event(Event::CursorLeft, FocusReveal::Keep)
                    .needs_redraw;
            }

            update
        }
    }

    fn set_thumb_offset(&mut self, direction: Direction, next: f32) -> bool {
        self.cancel_glides();
        let offset = match direction {
            Direction::Horizontal => &mut self.scroll_offset_x,
            Direction::Vertical => &mut self.scroll_offset_y,
        };
        let changed = (next - *offset).abs() > f32::EPSILON;
        *offset = next;
        changed
    }

    pub(crate) fn handle_primary_button(
        &mut self,
        event: Event<'_>,
        state: ElementState,
    ) -> Update<Message> {
        match state {
            ElementState::Pressed => {
                self.last_press = if self.cursor_in_bounds {
                    keyboard::Press::Chrome
                } else {
                    keyboard::Press::Outside
                };
                if let Some((direction, press)) =
                    self.scrollbar_at(self.cursor_position)
                        .and_then(|(direction, bar)| {
                            Some((direction, bar.press(self.cursor_position)?))
                        })
                {
                    return match press {
                        Press::Grab(grab) => {
                            self.cancel_glides();
                            self.thumb_drag = Some((direction, grab));
                            Update::redraw()
                        }
                        Press::Jump(offset) => {
                            Update::redraw_if(self.set_thumb_offset(direction, offset))
                        }
                    };
                }

                if self.cursor_in_viewport {
                    self.last_press = keyboard::Press::Content(TablePart::Body);
                    self.handle_body_event(event, FocusReveal::Reveal)
                } else if self.cursor_in_header {
                    self.last_press = keyboard::Press::Content(TablePart::Header);
                    self.handle_header_event(event, FocusReveal::Reveal)
                } else {
                    Update::none()
                }
            }
            ElementState::Released => {
                let was_dragging = self.thumb_drag.take().is_some();

                if was_dragging {
                    Update::redraw()
                } else {
                    let mut update = self.handle_header_event(event.clone(), FocusReveal::Reveal);

                    // A captured document must receive its final release even
                    // outside the clip, or it would keep dragging indefinitely.
                    if self.cursor_in_viewport || self.body.captures_pointer() {
                        let body_update = self.handle_body_event(event, FocusReveal::Reveal);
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
            let clip = self.visible_cells_rect();
            (&mut self.body, &mut self.header, clip)
        } else {
            return Update::none();
        };
        let mut update = target.handle_event(event.with_edit_viewport(clip));
        if target.has_focus() && sibling.has_focus() {
            update.needs_redraw |= sibling.clear_focus();
        }
        self.finish_child_update(update, FocusReveal::Keep)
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
                    self.handle_header_event(event.clone(), FocusReveal::Keep),
                    self.handle_body_event(event, FocusReveal::Keep),
                ]);
            }
            Some(WheelTarget::Outside) => return Update::none(),
            Some(WheelTarget::Body) => self.handle_body_event(event, FocusReveal::Keep),
            Some(WheelTarget::Header) => self.handle_header_event(event, FocusReveal::Keep),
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

    pub(crate) fn handle_scroll_key(
        &mut self,
        event: Event<'_>,
        target: Target,
    ) -> Update<Message> {
        let child = if self.header.has_focus() {
            &mut self.header
        } else if self.body.has_focus() {
            &mut self.body
        } else {
            let start = self.press_start();
            return self.scroll_from(target, ScrollOrigin::Press(start.as_ref()));
        };

        // Row navigation can focus a different cell. Reveal that new cell,
        // but do not snap back to an old cell while paging away from it or
        // after a nested pane has scrolled.
        let line = matches!(target, Target::LineUp | Target::LineDown);
        let before = if line { child.focused_rect() } else { None };
        let mut update = child.handle_event(event);
        if line && update.key_handled && before != child.focused_rect() {
            self.request_scroll_to_focus();
        }
        update.needs_redraw |= self.flush_pending_scroll_to_focus();
        keyboard::finish(update, target, |request| self.apply_scroll_request(request))
    }

    pub(crate) fn handle_focused_event(&mut self, event: Event<'_>) -> Update<Message> {
        // Scroll-only selectors and caret pages supply their own viewport
        // requests. Revealing the entire focused field would fight that request
        // for a tall editor, or move this table after a nested viewport consumed
        // it. Composition may also have refused the command altogether.
        let reveal_focus = if matches!(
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
        ) {
            FocusReveal::Keep
        } else {
            FocusReveal::Reveal
        };

        if self.header.has_focus() {
            self.handle_header_event(event, reveal_focus)
        } else if self.body.has_focus() {
            self.handle_body_event(event, reveal_focus)
        } else {
            Update::none()
        }
    }
}
