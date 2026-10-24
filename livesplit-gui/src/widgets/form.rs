//! Shared vertical scroll bounds and scrollbar interactions for form viewports.
//!
//! Callers own layout, gesture targeting and redraw requests. Offsets remain
//! clamped to synchronized content bounds; pointer coordinates and wheel pixels
//! must already be in logical window units.

use skia_safe::Point;
use winit::event::{ElementState, MouseButton, MouseScrollDelta};

use crate::{text_input::ScrollTarget, widgets::ScrollablePanelLayout};

/// Resolve a vertical scroll intention in logical pixels. `max_offset` is the
/// synchronized nonnegative overflow; a page is the visible content height,
/// excluding any fixed table header. Every result stays inside those bounds.
pub(crate) fn scroll_target_offset(
    target: ScrollTarget,
    offset: f32,
    max_offset: f32,
    viewport_height: f32,
) -> f32 {
    let page = viewport_height.max(0.0);

    match target {
        ScrollTarget::DocumentStart => 0.0,
        ScrollTarget::DocumentEnd => max_offset,
        ScrollTarget::PageUp => offset - page,
        ScrollTarget::PageDown => offset + page,
    }
    .clamp(0.0, max_offset)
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
    pub(crate) fn scroll_to(&mut self, target: ScrollTarget, viewport_height: f32) -> bool {
        self.set_scroll_offset(scroll_target_offset(
            target,
            self.scroll_offset,
            self.max_scroll_offset,
            viewport_height,
        ))
    }

    pub fn ensure_visible(
        &mut self,
        item_top: f32,
        item_bottom: f32,
        viewport: (f32, f32),
    ) -> bool {
        let (viewport_top, viewport_bottom) = viewport;
        let next_scroll_offset = if item_top < viewport_top {
            self.scroll_offset - (viewport_top - item_top)
        } else if item_bottom > viewport_bottom {
            self.scroll_offset + (item_bottom - viewport_bottom)
        } else {
            self.scroll_offset
        };

        self.set_scroll_offset(next_scroll_offset)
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
