//! Shared vertical scroll bounds and scrollbar interactions for form viewports.
//!
//! Callers own layout, gesture targeting and redraw requests. Offsets remain
//! clamped to synchronized content bounds; pointer coordinates and wheel pixels
//! must already be in logical window units.

use skia_safe::{Point, Rect};
use winit::event::{ElementState, MouseButton, MouseScrollDelta};

use crate::{
    text_input::ScrollTarget,
    widgets::{ScrollRequest, ScrollablePanelLayout},
};

/// Resolve a vertical scroll intention in logical pixels. `max_offset` is the
/// synchronized nonnegative overflow; a page is the visible content height,
/// excluding any fixed table header. Every result stays inside those bounds.
pub(crate) fn scroll_request_offset(
    request: ScrollRequest,
    offset: f32,
    max_offset: f32,
    viewport: Rect,
    layout_offset: f32,
) -> f32 {
    let page = viewport.height().max(0.0);

    match request {
        ScrollRequest::To(ScrollTarget::DocumentStart) => 0.0,
        ScrollRequest::To(ScrollTarget::DocumentEnd) => max_offset,
        ScrollRequest::To(ScrollTarget::PageUp) => offset - page,
        ScrollRequest::To(ScrollTarget::PageDown) => offset + page,
        ScrollRequest::ByAndReveal { delta, rect } => {
            let next = (offset + delta).clamp(0.0, max_offset);
            // Caret rectangles still refer to the most recent child layout.
            // Several commands (or a wheel event) can precede the next frame.
            let shift = next - layout_offset;
            visible_offset(
                next,
                rect.top - shift,
                rect.bottom - shift,
                (viewport.top, viewport.bottom),
            )
        }
    }
    .clamp(0.0, max_offset)
}

fn visible_offset(offset: f32, top: f32, bottom: f32, viewport: (f32, f32)) -> f32 {
    if top < viewport.0 {
        offset - (viewport.0 - top)
    } else if bottom > viewport.1 {
        offset + (bottom - viewport.1)
    } else {
        offset
    }
}

/// Logical pixels represented by one wheel line in continuous scroll areas.
/// Discrete consumers use the same distance to accumulate trackpad pixels into
/// steps, keeping scrolling independent of device DPI and event frequency.
pub const SCROLL_LINE_DISTANCE: f32 = 56.0;

pub trait ScrollLayout {
    fn scrollbar_thumb_contains(&self, point: Point) -> bool;

    fn scrollbar_thumb_drag_offset(&self, point: Point) -> Option<f32>;

    fn scrollbar_track_contains(&self, point: Point) -> bool;

    fn scroll_offset_for_track_click(&self, pointer_y: f32, max_scroll_offset: f32) -> Option<f32>;

    fn scroll_offset_for_thumb_drag(
        &self,
        pointer_y: f32,
        thumb_offset_y: f32,
        max_scroll_offset: f32,
    ) -> Option<f32>;
}

impl ScrollLayout for ScrollablePanelLayout {
    fn scrollbar_thumb_contains(&self, point: Point) -> bool {
        Self::scrollbar_thumb_contains(self, point)
    }

    fn scrollbar_thumb_drag_offset(&self, point: Point) -> Option<f32> {
        Self::scrollbar_thumb_drag_offset(self, point)
    }

    fn scrollbar_track_contains(&self, point: Point) -> bool {
        Self::scrollbar_track_contains(self, point)
    }

    fn scroll_offset_for_track_click(&self, pointer_y: f32, max_scroll_offset: f32) -> Option<f32> {
        Self::scroll_offset_for_track_click(self, pointer_y, max_scroll_offset)
    }

    fn scroll_offset_for_thumb_drag(
        &self,
        pointer_y: f32,
        thumb_offset_y: f32,
        max_scroll_offset: f32,
    ) -> Option<f32> {
        Self::scroll_offset_for_thumb_drag(self, pointer_y, thumb_offset_y, max_scroll_offset)
    }
}

// impl ScrollLayout for FormScreenLayout {
//     fn scrollbar_thumb_contains(&self, point: Point) -> bool {
//         Self::scrollbar_thumb_contains(self, point)
//     }

//     fn scrollbar_thumb_drag_offset(&self, point: Point) -> Option<f32> {
//         Self::scrollbar_thumb_drag_offset(self, point)
//     }

//     fn scrollbar_track_contains(&self, point: Point) -> bool {
//         Self::scrollbar_track_contains(self, point)
//     }

//     fn scroll_offset_for_track_click(&self, pointer_y: f32, max_scroll_offset: f32) -> Option<f32> {
//         Self::scroll_offset_for_track_click(self, pointer_y, max_scroll_offset)
//     }

//     fn scroll_offset_for_thumb_drag(
//         &self,
//         pointer_y: f32,
//         thumb_offset_y: f32,
//         max_scroll_offset: f32,
//     ) -> Option<f32> {
//         Self::scroll_offset_for_thumb_drag(self, pointer_y, thumb_offset_y, max_scroll_offset)
//     }
// }

pub struct ScrollState {
    cursor_position: Point,
    scroll_offset: f32,
    // Coordinate origin of the retained child geometry, independently of input
    // that has changed the offset since the most recent successful layout.
    layout_offset: f32,
    max_scroll_offset: f32,
    scrollbar_drag: Option<ScrollbarDragState>,
}

#[derive(Clone, Copy)]
struct ScrollbarDragState {
    thumb_offset_y: f32,
}

impl Default for ScrollState {
    fn default() -> Self {
        Self::new()
    }
}

impl ScrollState {
    pub fn new() -> Self {
        Self {
            cursor_position: Point::new(0.0, 0.0),
            scroll_offset: 0.0,
            layout_offset: 0.0,
            max_scroll_offset: 0.0,
            scrollbar_drag: None,
        }
    }

    pub fn cursor_position(&self) -> Point {
        self.cursor_position
    }

    pub fn scroll_offset(&self) -> f32 {
        self.scroll_offset
    }

    /// Publish the scroll origin used by a successfully placed child. Call after
    /// child layout, never after input alone; caret requests carry that geometry.
    pub(crate) fn did_layout(&mut self) {
        self.layout_offset = self.scroll_offset;
    }

    pub fn is_dragging(&self) -> bool {
        self.scrollbar_drag.is_some()
    }

    pub fn sync_bounds(&mut self, max_scroll_offset: f32) -> bool {
        self.max_scroll_offset = max_scroll_offset;
        let clamped = self.scroll_offset.clamp(0.0, self.max_scroll_offset);
        let changed = (clamped - self.scroll_offset).abs() > f32::EPSILON;
        self.scroll_offset = clamped;
        changed
    }

    pub fn set_scroll_offset(&mut self, scroll_offset: f32) -> bool {
        let clamped = scroll_offset.clamp(0.0, self.max_scroll_offset);

        if (clamped - self.scroll_offset).abs() <= f32::EPSILON {
            return false;
        }

        self.scroll_offset = clamped;
        true
    }

    /// Apply an explicit scroll request without changing focus or its caret.
    pub(crate) fn apply_request(&mut self, request: ScrollRequest, viewport: Rect) -> bool {
        self.set_scroll_offset(scroll_request_offset(
            request,
            self.scroll_offset,
            self.max_scroll_offset,
            viewport,
            self.layout_offset,
        ))
    }

    pub fn ensure_visible(
        &mut self,
        item_top: f32,
        item_bottom: f32,
        viewport: (f32, f32),
    ) -> bool {
        self.set_scroll_offset(visible_offset(
            self.scroll_offset,
            item_top,
            item_bottom,
            viewport,
        ))
    }

    /// Update hit testing without continuing an in-progress drag or selection.
    pub fn set_pointer_position(&mut self, position: Point) {
        self.cursor_position = position;
    }

    pub fn handle_cursor_moved(
        &mut self,
        layout: Option<&impl ScrollLayout>,
        position: Point,
    ) -> bool {
        self.cursor_position = position;

        let Some(drag) = self.scrollbar_drag else {
            return false;
        };

        let Some(layout) = layout else {
            return false;
        };

        let Some(next_scroll_offset) = layout.scroll_offset_for_thumb_drag(
            position.y,
            drag.thumb_offset_y,
            self.max_scroll_offset,
        ) else {
            return false;
        };

        let next_scroll_offset = next_scroll_offset.clamp(0.0, self.max_scroll_offset);

        if (next_scroll_offset - self.scroll_offset).abs() <= f32::EPSILON {
            return false;
        }

        self.scroll_offset = next_scroll_offset;
        true
    }

    pub fn handle_mouse_input(
        &mut self,
        layout: Option<&impl ScrollLayout>,
        state: ElementState,
        button: MouseButton,
    ) -> bool {
        if button != MouseButton::Left {
            return false;
        }

        match state {
            ElementState::Pressed => {
                let Some(layout) = layout else {
                    return false;
                };

                if let Some(thumb_offset_y) =
                    layout.scrollbar_thumb_drag_offset(self.cursor_position)
                {
                    self.scrollbar_drag = Some(ScrollbarDragState { thumb_offset_y });
                    return true;
                }

                let Some(next_scroll_offset) = layout
                    .scrollbar_track_contains(self.cursor_position)
                    .then(|| {
                        layout
                            .scroll_offset_for_track_click(
                                self.cursor_position.y,
                                self.max_scroll_offset,
                            )
                            .unwrap_or(0.0)
                    })
                else {
                    return false;
                };

                let next_scroll_offset = next_scroll_offset.clamp(0.0, self.max_scroll_offset);
                let changed = (next_scroll_offset - self.scroll_offset).abs() > f32::EPSILON;
                self.scroll_offset = next_scroll_offset;
                changed
            }
            ElementState::Released => self.scrollbar_drag.take().is_some(),
        }
    }

    pub fn handle_mouse_wheel(&mut self, delta: &MouseScrollDelta) -> bool {
        if self.max_scroll_offset <= 0.0 {
            return false;
        }

        let scroll_amount = match delta {
            MouseScrollDelta::LineDelta(_, y) => *y * SCROLL_LINE_DISTANCE,
            MouseScrollDelta::PixelDelta(delta) => delta.y as f32,
            // Future delta units need an explicit conversion before scrolling.
            _ => 0.0,
        };

        let next_scroll_offset =
            (self.scroll_offset - scroll_amount).clamp(0.0, self.max_scroll_offset);

        if (next_scroll_offset - self.scroll_offset).abs() <= f32::EPSILON {
            return false;
        }

        self.scroll_offset = next_scroll_offset;
        true
    }
}

#[cfg(test)]
mod tests {
    //! Pure pre-scroll caret coordinates and bounded reveal behavior, in logical
    //! pixels. Native key interpretation and window layout are outside this seam.

    use crate::widgets::{ScrollRequest, form::scroll_request_offset};
    use skia_safe::Rect;

    #[test]
    fn page_reveal_compensates_for_the_actual_clamped_scroll() {
        let viewport = Rect::from_xywh(0.0, 10.0, 100.0, 100.0);

        for (delta, caret_y, max, expected) in [
            (100.0, 145.0, 200.0, 120.0),
            (100.0, 100.0, 70.0, 70.0),
            (-100.0, -40.0, 200.0, 0.0),
            (0.0, 111.0, 200.0, 31.0),
        ] {
            let request = ScrollRequest::ByAndReveal {
                delta,
                rect: Rect::from_xywh(0.0, caret_y, 1.0, 10.0),
            };

            assert_eq!(
                scroll_request_offset(request, 20.0, max, viewport, 20.0),
                expected
            );
        }

        // The previous page changed the offset from 20 to 120 without a layout.
        // The second caret rectangle must compensate for both page movements.
        let request = ScrollRequest::ByAndReveal {
            delta: 100.0,
            rect: Rect::from_xywh(0.0, 245.0, 1.0, 10.0),
        };

        assert_eq!(
            scroll_request_offset(request, 120.0, 300.0, viewport, 20.0),
            220.0
        );
    }
}
