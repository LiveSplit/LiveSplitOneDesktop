//! Owns the existing scrollbar geometry, pointer hit tests and drag-to-offset math.
//! Event routing, offsets and rendering remain in the parent panel. All rectangles
//! and offsets refer to that panel's latest layout; track geometry takes priority
//! over underlying content so hover routing agrees with the drawn scrollbars.

use crate::{
    skia_safe::{Point, Rect},
    widgets::containers::{
        geometry::rect_contains as rect_contains_with_slop, table_viewport::TableViewport,
    },
};

impl<Message, P> TableViewport<Message, P> {
    pub(crate) fn contains_cursor(&self, position: Point) -> bool {
        position.x >= self.rect.left
            && position.x <= self.rect.right
            && position.y >= self.rect.top
            && position.y <= self.rect.bottom
    }

    pub(crate) fn contains_viewport_cursor(&self, position: Point) -> bool {
        position.x >= self.content_rect.left
            && position.x <= self.content_rect.right
            && position.y >= self.content_rect.top
            && position.y <= self.content_rect.bottom
            && !self.cursor_over_scrollbar(position)
    }

    pub(crate) fn contains_header_cursor(&self, position: Point) -> bool {
        position.x >= self.header_rect.left
            && position.x <= self.header_rect.right
            && position.y >= self.header_rect.top
            && position.y <= self.header_rect.bottom
    }

    fn cursor_over_scrollbar(&self, position: Point) -> bool {
        // The custom scrollbars intentionally overlap the content area by a few
        // pixels because the track is inset from the panel edge. Without this
        // guard, the viewport underneath still receives hover/cursor events in
        // those shared pixels, so the mouse cursor appears to be offset from
        // the rendered scrollbar. We therefore give the scrollbar geometry
        // priority whenever the cursor is on top of either track.
        self.horizontal_scrollbar_track_rect()
            .is_some_and(|track_rect| rect_contains_with_slop(track_rect, position, 0.0))
            || self
                .vertical_scrollbar_track_rect()
                .is_some_and(|track_rect| rect_contains_with_slop(track_rect, position, 0.0))
    }

    pub(crate) fn horizontal_scrollbar_track_rect(&self) -> Option<Rect> {
        if self.max_scroll_offset_x <= f32::EPSILON {
            return None;
        }

        Some(Rect::from_xywh(
            self.inner_rect.left + self.style.scrollbar_margin,
            self.inner_rect.bottom - self.style.scrollbar_margin - self.style.scrollbar_width,
            (self.content_rect.width() - self.style.scrollbar_margin * 2.0).max(1.0),
            self.style.scrollbar_width,
        ))
    }

    pub(crate) fn horizontal_scrollbar_thumb_rect(&self) -> Option<Rect> {
        let track_rect = self.horizontal_scrollbar_track_rect()?;
        // Content without length is entirely visible; otherwise the true share
        // is visible, even for content shorter than one point.
        let visible_fraction = if self.child_width > 0.0 {
            (self.content_rect.width() / self.child_width).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let thumb_width = (track_rect.width() * visible_fraction)
            .max(self.style.scrollbar_min_thumb_height)
            .min(track_rect.width());
        let thumb_travel = (track_rect.width() - thumb_width).max(0.0);
        let thumb_left = if self.max_scroll_offset_x <= f32::EPSILON {
            track_rect.left
        } else {
            track_rect.left
                + (self.scroll_offset_x / self.max_scroll_offset_x).clamp(0.0, 1.0) * thumb_travel
        };

        Some(Rect::from_xywh(
            thumb_left,
            track_rect.top,
            thumb_width,
            track_rect.height(),
        ))
    }

    pub(crate) fn vertical_scrollbar_track_rect(&self) -> Option<Rect> {
        if self.max_scroll_offset_y <= f32::EPSILON {
            return None;
        }

        Some(Rect::from_xywh(
            self.inner_rect.right - self.style.scrollbar_margin - self.style.scrollbar_width,
            self.content_rect.top + self.style.scrollbar_margin,
            self.style.scrollbar_width,
            (self.content_rect.height() - self.style.scrollbar_margin * 2.0).max(1.0),
        ))
    }

    pub(crate) fn vertical_scrollbar_thumb_rect(&self) -> Option<Rect> {
        let track_rect = self.vertical_scrollbar_track_rect()?;
        // Content without length is entirely visible; otherwise the true share
        // is visible, even for content shorter than one point.
        let visible_fraction = if self.child_height > 0.0 {
            (self.content_rect.height() / self.child_height).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let thumb_height = (track_rect.height() * visible_fraction)
            .max(self.style.scrollbar_min_thumb_height)
            .min(track_rect.height());
        let thumb_travel = (track_rect.height() - thumb_height).max(0.0);
        let thumb_top = if self.max_scroll_offset_y <= f32::EPSILON {
            track_rect.top
        } else {
            track_rect.top
                + (self.scroll_offset_y / self.max_scroll_offset_y).clamp(0.0, 1.0) * thumb_travel
        };

        Some(Rect::from_xywh(
            track_rect.left,
            thumb_top,
            track_rect.width(),
            thumb_height,
        ))
    }

    pub(crate) fn horizontal_scrollbar_thumb_drag_offset(&self) -> Option<f32> {
        let thumb_rect = self.horizontal_scrollbar_thumb_rect()?;
        rect_contains_with_slop(thumb_rect, self.cursor_position, 4.0)
            .then_some(self.cursor_position.x - thumb_rect.left)
    }

    pub(crate) fn vertical_scrollbar_thumb_drag_offset(&self) -> Option<f32> {
        let thumb_rect = self.vertical_scrollbar_thumb_rect()?;
        rect_contains_with_slop(thumb_rect, self.cursor_position, 4.0)
            .then_some(self.cursor_position.y - thumb_rect.top)
    }

    pub(crate) fn horizontal_scrollbar_track_contains(&self) -> bool {
        self.horizontal_scrollbar_track_rect()
            .is_some_and(|track_rect| {
                rect_contains_with_slop(track_rect, self.cursor_position, 4.0)
            })
    }

    pub(crate) fn vertical_scrollbar_track_contains(&self) -> bool {
        self.vertical_scrollbar_track_rect()
            .is_some_and(|track_rect| {
                rect_contains_with_slop(track_rect, self.cursor_position, 4.0)
            })
    }

    pub(crate) fn horizontal_scroll_offset_for_track_click(&self) -> Option<f32> {
        let thumb_rect = self.horizontal_scrollbar_thumb_rect()?;
        self.horizontal_scroll_offset_for_thumb_drag(
            self.cursor_position.x,
            thumb_rect.width() * 0.5,
        )
    }

    pub(crate) fn vertical_scroll_offset_for_track_click(&self) -> Option<f32> {
        let thumb_rect = self.vertical_scrollbar_thumb_rect()?;
        self.vertical_scroll_offset_for_thumb_drag(
            self.cursor_position.y,
            thumb_rect.height() * 0.5,
        )
    }

    pub(crate) fn horizontal_scroll_offset_for_thumb_drag(
        &self,
        pointer_x: f32,
        thumb_offset_x: f32,
    ) -> Option<f32> {
        let track_rect = self.horizontal_scrollbar_track_rect()?;
        let thumb_rect = self.horizontal_scrollbar_thumb_rect()?;
        let thumb_travel = (track_rect.width() - thumb_rect.width()).max(0.0);

        if thumb_travel <= f32::EPSILON || self.max_scroll_offset_x <= f32::EPSILON {
            return Some(0.0);
        }

        let thumb_left = (pointer_x - thumb_offset_x)
            .clamp(track_rect.left, track_rect.right - thumb_rect.width());
        let progress = (thumb_left - track_rect.left) / thumb_travel;
        Some(progress * self.max_scroll_offset_x)
    }

    pub(crate) fn vertical_scroll_offset_for_thumb_drag(
        &self,
        pointer_y: f32,
        thumb_offset_y: f32,
    ) -> Option<f32> {
        let track_rect = self.vertical_scrollbar_track_rect()?;
        let thumb_rect = self.vertical_scrollbar_thumb_rect()?;
        let thumb_travel = (track_rect.height() - thumb_rect.height()).max(0.0);

        if thumb_travel <= f32::EPSILON || self.max_scroll_offset_y <= f32::EPSILON {
            return Some(0.0);
        }

        let thumb_top = (pointer_y - thumb_offset_y)
            .clamp(track_rect.top, track_rect.bottom - thumb_rect.height());
        let progress = (thumb_top - track_rect.top) / thumb_travel;
        Some(progress * self.max_scroll_offset_y)
    }
}
