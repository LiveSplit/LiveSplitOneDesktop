//! Owns the existing scrollbar geometry, pointer hit tests and drag-to-offset math.
//! Event routing, offsets and rendering remain in the parent panel. All rectangles
//! and offsets refer to that panel's latest layout; track geometry takes priority
//! over underlying content so hover routing agrees with the drawn scrollbars.

use crate::{
    skia_safe::{Point, Rect},
    widgets::containers::{
        geometry::rect_contains as rect_contains_with_slop,
        scrollbar::{ThumbAxis, ThumbSpan},
        table_viewport::TableViewport,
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

    fn horizontal_thumb_axis(&self) -> Option<(Rect, ThumbAxis)> {
        let track_rect = self.horizontal_scrollbar_track_rect()?;
        let axis = ThumbAxis {
            track_start: track_rect.left,
            track_length: track_rect.width(),
            visible: self.content_rect.width(),
            content: self.child_width,
            min_thumb: self.style.scrollbar_min_thumb_height,
            thickness: track_rect.height(),
        };
        Some((track_rect, axis))
    }

    fn horizontal_thumb_rect(track_rect: Rect, thumb: ThumbSpan) -> Rect {
        Rect::from_xywh(
            thumb.start,
            track_rect.top,
            thumb.length,
            track_rect.height(),
        )
    }

    /// The resting horizontal thumb, for hit testing, dragging and track clicks.
    pub(crate) fn horizontal_scrollbar_thumb_rect(&self) -> Option<Rect> {
        let (track_rect, axis) = self.horizontal_thumb_axis()?;
        Some(Self::horizontal_thumb_rect(
            track_rect,
            axis.thumb(self.scroll_offset_x),
        ))
    }

    /// The horizontal thumb as painted, compressed while AppKit rubber-bands
    /// the body (see `ThumbAxis::painted`).
    pub(crate) fn horizontal_scrollbar_painted_thumb_rect(&self) -> Option<Rect> {
        let (track_rect, axis) = self.horizontal_thumb_axis()?;
        Some(Self::horizontal_thumb_rect(
            track_rect,
            axis.painted(self.scroll_offset_x),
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

    fn vertical_thumb_axis(&self) -> Option<(Rect, ThumbAxis)> {
        let track_rect = self.vertical_scrollbar_track_rect()?;
        let axis = ThumbAxis {
            track_start: track_rect.top,
            track_length: track_rect.height(),
            visible: self.content_rect.height(),
            content: self.child_height,
            min_thumb: self.style.scrollbar_min_thumb_height,
            thickness: track_rect.width(),
        };
        Some((track_rect, axis))
    }

    fn vertical_thumb_rect(track_rect: Rect, thumb: ThumbSpan) -> Rect {
        Rect::from_xywh(
            track_rect.left,
            thumb.start,
            track_rect.width(),
            thumb.length,
        )
    }

    /// The resting vertical thumb, for hit testing, dragging and track clicks.
    pub(crate) fn vertical_scrollbar_thumb_rect(&self) -> Option<Rect> {
        let (track_rect, axis) = self.vertical_thumb_axis()?;
        Some(Self::vertical_thumb_rect(
            track_rect,
            axis.thumb(self.scroll_offset_y),
        ))
    }

    /// The vertical thumb as painted, compressed while AppKit rubber-bands the
    /// body (see `ThumbAxis::painted`).
    pub(crate) fn vertical_scrollbar_painted_thumb_rect(&self) -> Option<Rect> {
        let (track_rect, axis) = self.vertical_thumb_axis()?;
        Some(Self::vertical_thumb_rect(
            track_rect,
            axis.painted(self.scroll_offset_y),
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
