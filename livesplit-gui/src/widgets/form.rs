//! Shared vertical scroll bounds and scrollbar interactions for form viewports.
//!
//! Callers own layout and gesture targeting. Explicit destinations remain
//! bounded while native elastic samples may move beyond the document. Pointer
//! coordinates and wheel pixels are already in logical window units.

use skia_safe::{Point, Rect};
use winit::event::{ElementState, MouseButton, MouseScrollDelta};

use crate::{
    FrameRequest, ScrollFrame,
    scroll::{Axis, Binding, visible_offset},
    widgets::{ScrollRequest, ScrollablePanelLayout},
};

pub(crate) use crate::scroll::request_offset as scroll_request_offset;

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
    position: Axis,
    native: Binding,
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
            position: Axis::default(),
            native: Binding::new(),
            scrollbar_drag: None,
        }
    }

    pub fn cursor_position(&self) -> Point {
        self.cursor_position
    }

    pub fn scroll_offset(&self) -> f32 {
        self.position.offset()
    }

    /// Publish the scroll origin used by a successfully placed child. Call after
    /// child layout, never after input alone; caret requests carry that geometry.
    pub(crate) fn did_layout(&mut self) {
        self.position.did_layout();
    }

    pub fn is_dragging(&self) -> bool {
        self.scrollbar_drag.is_some()
    }

    pub fn sync_bounds(&mut self, max_scroll_offset: f32) -> bool {
        self.position.sync_bounds(max_scroll_offset)
    }

    pub(crate) fn bind_native(&mut self, frame: ScrollFrame<'_>) {
        self.native.bind(frame);
    }

    pub(crate) fn frame_request(&self) -> FrameRequest {
        self.native.frame_request()
    }

    pub(crate) fn is_native(&self) -> bool {
        self.native.is_native()
    }

    pub(crate) fn set_visible_clip(&self, clip: Rect) {
        self.native.set_clip(clip);
    }

    pub(crate) fn sync_layout(
        &mut self,
        viewport: Rect,
        document_height: f32,
        max_scroll_offset: f32,
    ) -> bool {
        if let Some(origin) = self.native.synchronize(
            viewport,
            (viewport.width(), document_height),
            Point::new(0.0, self.position.offset()),
        ) {
            self.position.adopt_native(max_scroll_offset, origin.y)
        } else {
            self.sync_bounds(max_scroll_offset)
        }
    }

    pub fn set_scroll_offset(&mut self, scroll_offset: f32) -> bool {
        self.position.set_offset(scroll_offset)
    }

    /// Apply an explicit scroll request without changing focus or its caret.
    pub(crate) fn apply_request(&mut self, request: ScrollRequest, viewport: Rect) -> bool {
        self.set_scroll_offset(scroll_request_offset(
            request,
            self.position.offset(),
            self.position.max_offset(),
            viewport,
            self.position.layout_offset(),
        ))
    }

    pub fn ensure_visible(
        &mut self,
        item_top: f32,
        item_bottom: f32,
        viewport: (f32, f32),
    ) -> bool {
        self.set_scroll_offset(visible_offset(
            self.position.offset(),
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
            self.position.max_offset(),
        ) else {
            return false;
        };

        self.position.set_offset(next_scroll_offset)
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
                                self.position.max_offset(),
                            )
                            .unwrap_or(0.0)
                    })
                else {
                    return false;
                };

                self.position.sync_offset(next_scroll_offset)
            }
            ElementState::Released => self.scrollbar_drag.take().is_some(),
        }
    }

    pub fn handle_mouse_wheel(&mut self, delta: &MouseScrollDelta) -> bool {
        if self.position.max_offset() <= 0.0 {
            return false;
        }

        let scroll_amount = match delta {
            MouseScrollDelta::LineDelta(_, y) => *y * SCROLL_LINE_DISTANCE,
            MouseScrollDelta::PixelDelta(delta) => delta.y as f32,
            // Future delta units need an explicit conversion before scrolling.
            _ => 0.0,
        };

        self.position
            .set_offset(self.position.offset() - scroll_amount)
    }
}

#[cfg(test)]
mod tests {
    //! Preserve the interaction boundary's exact-position versus redraw policy.
    //! Pure axis tests alone cannot detect a caller choosing the wrong operation.

    use crate::widgets::form::{ScrollLayout, ScrollState};
    use skia_safe::Point;
    use winit::{
        dpi::PhysicalPosition,
        event::{ElementState, MouseButton, MouseScrollDelta},
    };

    // Half EPSILON below one is representable, while remaining below the
    // existing logical-pixel threshold used by interaction redraw decisions.
    const INITIAL_OFFSET: f32 = 1.0;
    const SUBTHRESHOLD_CHANGE: f32 = f32::EPSILON * 0.5;

    enum Hit {
        Thumb,
        Track,
    }

    struct Layout {
        hit: Hit,
        destination: f32,
    }

    impl ScrollLayout for Layout {
        fn scrollbar_thumb_contains(&self, _point: Point) -> bool {
            matches!(self.hit, Hit::Thumb)
        }

        fn scrollbar_thumb_drag_offset(&self, point: Point) -> Option<f32> {
            self.scrollbar_thumb_contains(point).then_some(0.0)
        }

        fn scrollbar_track_contains(&self, _point: Point) -> bool {
            matches!(self.hit, Hit::Track)
        }

        fn scroll_offset_for_track_click(
            &self,
            _pointer_y: f32,
            _max_scroll_offset: f32,
        ) -> Option<f32> {
            Some(self.destination)
        }

        fn scroll_offset_for_thumb_drag(
            &self,
            _pointer_y: f32,
            _thumb_offset_y: f32,
            _max_scroll_offset: f32,
        ) -> Option<f32> {
            Some(self.destination)
        }
    }

    #[track_caller]
    fn state_at_initial_offset() -> ScrollState {
        let mut state = ScrollState::new();
        state.sync_bounds(INITIAL_OFFSET * 2.0);
        assert!(state.set_scroll_offset(INITIAL_OFFSET));
        state
    }

    #[test]
    fn track_click_retains_a_subthreshold_position_without_redraw() {
        let mut state = state_at_initial_offset();
        let layout = Layout {
            hit: Hit::Track,
            destination: INITIAL_OFFSET - SUBTHRESHOLD_CHANGE,
        };

        assert!(
            !state.handle_mouse_input(Some(&layout), ElementState::Pressed, MouseButton::Left,)
        );
        assert_eq!(state.scroll_offset(), layout.destination);
    }

    #[test]
    fn thumb_drag_ignores_a_subthreshold_position() {
        let mut state = state_at_initial_offset();
        let layout = Layout {
            hit: Hit::Thumb,
            destination: INITIAL_OFFSET - SUBTHRESHOLD_CHANGE,
        };

        assert!(state.handle_mouse_input(Some(&layout), ElementState::Pressed, MouseButton::Left,));
        assert!(!state.handle_cursor_moved(Some(&layout), Point::new(0.0, 0.0)));
        assert_eq!(state.scroll_offset(), INITIAL_OFFSET);
    }

    #[test]
    fn wheel_ignores_a_subthreshold_position() {
        let mut state = state_at_initial_offset();
        let delta = MouseScrollDelta::PixelDelta(PhysicalPosition::new(
            0.0,
            f64::from(SUBTHRESHOLD_CHANGE),
        ));

        assert!(!state.handle_mouse_wheel(&delta));
        assert_eq!(state.scroll_offset(), INITIAL_OFFSET);
    }
}
