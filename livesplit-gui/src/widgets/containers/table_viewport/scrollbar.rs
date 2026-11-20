//! Places table tracks relative to the fixed header and scrolling body.
//! The shared scrollbar owns thumb geometry, hit testing and painting. Only
//! the bottom track consumes layout space; rows extend under the right track.

use crate::{
    graphics::Point,
    scroll::scrollbar::{Direction, HitArea, Scrollbar},
    widgets::containers::table_viewport::TableViewport,
};

impl<Message, P> TableViewport<Message, P> {
    pub(crate) fn contains_cursor(&self, position: Point) -> bool {
        position.x >= self.rect.left
            && position.x <= self.rect.right
            && position.y >= self.rect.top
            && position.y <= self.rect.bottom
    }

    pub(crate) fn contains_viewport_cursor(&self, position: Point) -> bool {
        let cells = self.visible_cells_rect();
        position.x >= cells.left
            && position.x < cells.right
            && position.y >= cells.top
            && position.y <= cells.bottom
            && self.scrollbar_at(position).is_none()
    }

    pub(crate) fn contains_header_cursor(&self, position: Point) -> bool {
        position.x >= self.header_rect.left
            && position.x <= self.header_rect.right
            && position.y >= self.header_rect.top
            && position.y <= self.header_rect.bottom
    }

    pub(crate) fn scrollbar(&self, direction: Direction) -> Option<Scrollbar> {
        let (host, visible, content, offset) = match direction {
            Direction::Horizontal if self.max_scroll_offset_x > f32::EPSILON => (
                self.inner_rect,
                self.content_rect.width(),
                self.child_width,
                self.scroll_offset_x,
            ),
            Direction::Vertical if self.max_scroll_offset_y > f32::EPSILON => (
                self.content_rect,
                self.content_rect.height(),
                self.child_height,
                self.scroll_offset_y,
            ),
            _ => return None,
        };
        Some(Scrollbar::new(
            direction,
            direction.track(host, &self.style),
            visible,
            content,
            offset,
            &self.style,
            HitArea::Padded,
        ))
    }

    pub(crate) fn scrollbar_at(&self, position: Point) -> Option<(Direction, Scrollbar)> {
        // Use one hit order for pressing and highlighting where grab margins meet.
        [Direction::Vertical, Direction::Horizontal]
            .into_iter()
            .find_map(|direction| {
                let bar = self.scrollbar(direction)?;
                bar.track_contains(position).then_some((direction, bar))
            })
    }

    pub(crate) fn highlighted_bar(&self) -> Option<Direction> {
        self.thumb_drag.map(|(direction, _)| direction).or_else(|| {
            self.cursor_in_bounds
                .then(|| self.scrollbar_at(self.cursor_position))?
                .and_then(|(direction, bar)| bar.hovered(self.cursor_position).then_some(direction))
        })
    }
}
