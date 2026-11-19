//! Shared vertical scroll bounds and scrollbar interactions for form viewports.
//!
//! Callers own layout and gesture targeting. Explicit destinations remain
//! bounded while native elastic samples may move beyond the document. Pointer
//! coordinates and wheel pixels are already in logical window units.

use crate::{
    FrameRequest, ScrollFrame,
    graphics::{Point, Rect},
    input::{ElementState, MouseButton, MouseScrollDelta, ScrollSource},
    platform::input::wheel,
    scroll::{Axis, Binding, Glide, visible_offset},
    widgets::{ScrollRequest, ScrollablePanelLayout},
};
use std::time::Instant;

pub(crate) use crate::scroll::request_offset as scroll_request_offset;

/// Logical pixels represented by one wheel line in continuous scroll areas,
/// as the platform's wheel policy chooses it (see `platform::input::wheel`).
/// Discrete consumers use the same distance to accumulate trackpad pixels into
/// steps, keeping scrolling independent of device DPI and event frequency.
pub const SCROLL_LINE_DISTANCE: f32 = wheel::LINE_DISTANCE;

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
    // Wheel notches gliding toward their target (see `scroll::Glide`).
    glide: Glide,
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
            glide: Glide::default(),
        }
    }

    pub fn cursor_position(&self) -> Point {
        self.cursor_position
    }

    pub fn scroll_offset(&self) -> f32 {
        self.position.offset()
    }

    /// Vertical range, including at either content edge. Wheel targeting uses
    /// the range to distinguish a full viewport from a document that fits.
    pub(crate) fn max_scroll_offset(&self) -> f32 {
        self.position.max_offset()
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
        self.native
            .frame_request()
            .merge(FrameRequest::new(self.glide.is_active(), None))
    }

    /// Advance a wheel glide to the frame at `now`. Returns whether the
    /// offset changed.
    pub(crate) fn advance_glide(&mut self, now: Instant) -> bool {
        self.glide
            .advance(now, self.position.offset(), self.position.max_offset())
            .is_some_and(|offset| self.position.sync_offset(offset))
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

    /// Move to an explicit offset. A glide in progress stops, also when the
    /// offset is already there, so it cannot carry the content away from a
    /// requested position afterwards.
    pub fn set_scroll_offset(&mut self, scroll_offset: f32) -> bool {
        self.glide.cancel();
        self.position.set_offset(scroll_offset)
    }

    /// Apply an explicit scroll request without changing focus or its caret.
    /// Like any explicit offset, it stops a wheel glide even when the
    /// destination is where the content already is (Page Up at the top).
    pub(crate) fn apply_request(&mut self, request: ScrollRequest, viewport: Rect) -> bool {
        self.set_scroll_offset(scroll_request_offset(
            request,
            self.position.offset(),
            self.position.max_offset(),
            viewport,
            self.position.layout_offset(),
        ))
    }

    /// Reveal a focused item. Like an explicit request, this stops a wheel
    /// glide even when the item is already visible, so the glide cannot carry
    /// the newly focused item out of view.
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

        // The pointer owns the offset while it drags, also over a glide that
        // wheel input started during the drag.
        self.glide.cancel();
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
                    // The pointer takes over from any wheel glide.
                    self.glide.cancel();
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

                self.glide.cancel();
                self.position.sync_offset(next_scroll_offset)
            }
            ElementState::Released => self.scrollbar_drag.take().is_some(),
        }
    }

    /// Scroll for a wheel event. With `glide` set (the style's resolved
    /// policy), whole wheel notches glide on the following frames (see
    /// `platform::input::wheel`); everything else lands at once.
    pub fn handle_mouse_wheel(
        &mut self,
        delta: &MouseScrollDelta,
        source: ScrollSource,
        glide: bool,
    ) -> bool {
        if self.position.max_offset() <= 0.0 {
            return false;
        }

        let scroll_amount = match delta {
            MouseScrollDelta::LineDelta { lines: (_, y), .. } => *y * SCROLL_LINE_DISTANCE,
            MouseScrollDelta::PixelDelta(delta) => delta.y as f32,
        };

        self.scroll_by_wheel(scroll_amount, glide && wheel::glides(delta, source))
    }

    /// Move by a wheel's logical `amount` (positive scrolls toward the start),
    /// gliding when `glide` is set and landing at once, without any glide in
    /// progress, otherwise. The platform decision stays with the caller, so
    /// this is testable without reading system wheel settings.
    fn scroll_by_wheel(&mut self, amount: f32, glide: bool) -> bool {
        if glide {
            return self
                .glide
                .push(-amount, self.position.offset(), self.position.max_offset());
        }

        self.glide.cancel();
        self.position.set_offset(self.position.offset() - amount)
    }
}

#[cfg(test)]
mod tests {
    //! Preserve the interaction boundary's exact-position versus redraw policy.
    //! Pure axis tests alone cannot detect a caller choosing the wrong operation.

    use crate::{
        graphics::Point,
        input::{ElementState, MouseButton, MouseScrollDelta, ScrollSource},
        widgets::form::{ScrollLayout, ScrollState},
    };
    use dpi::PhysicalPosition;
    use std::time::{Duration, Instant};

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

        assert!(!state.handle_mouse_wheel(&delta, ScrollSource::Unknown, false));
        assert_eq!(state.scroll_offset(), INITIAL_OFFSET);
    }

    #[test]
    fn wheel_glides_over_frames_and_explicit_moves_stop_the_glide() {
        // Chrome's duration for a 100 pixel notch.
        const GLIDE: Duration = Duration::from_millis(200);
        let start = Instant::now();
        let mut state = ScrollState::new();
        state.sync_bounds(1000.0);

        // A gliding notch only asks for frames until a frame moves it.
        assert!(state.scroll_by_wheel(-100.0, true));
        assert_eq!(state.scroll_offset(), 0.0);
        assert!(state.frame_request().animation);

        assert!(!state.advance_glide(start));
        assert!(state.advance_glide(start + GLIDE / 2));
        let halfway = state.scroll_offset();
        // Chrome's ease-in-out is symmetric: half the time, half the way.
        assert!((halfway - 50.0).abs() < 0.5, "{halfway}");
        assert!(state.advance_glide(start + GLIDE));
        assert_eq!(state.scroll_offset(), 100.0);
        assert!(!state.frame_request().animation);

        // An explicit destination wins over a glide in progress.
        assert!(state.scroll_by_wheel(-100.0, true));
        state.advance_glide(start + GLIDE);
        assert!(state.set_scroll_offset(10.0));
        assert!(!state.frame_request().animation);
        assert!(!state.advance_glide(start + GLIDE * 2));
        assert_eq!(state.scroll_offset(), 10.0);

        // A non-gliding wheel step lands at once and stops a glide too.
        assert!(state.scroll_by_wheel(-100.0, true));
        assert!(state.scroll_by_wheel(-5.0, false));
        assert_eq!(state.scroll_offset(), 15.0);
        assert!(!state.frame_request().animation);
    }

    #[test]
    fn explicit_moves_stop_a_glide_even_when_they_do_not_move_the_content() {
        let mut state = ScrollState::new();
        state.sync_bounds(1000.0);

        // A focus reveal of an item that is already visible.
        assert!(state.scroll_by_wheel(-100.0, true));
        assert!(!state.ensure_visible(10.0, 20.0, (0.0, 500.0)));
        assert!(!state.frame_request().animation);
        assert!(!state.advance_glide(Instant::now() + Duration::from_secs(1)));
        assert_eq!(state.scroll_offset(), 0.0);

        // Dragging the thumb after wheel input started a glide.
        let layout = Layout {
            hit: Hit::Thumb,
            destination: 300.0,
        };
        assert!(state.handle_mouse_input(Some(&layout), ElementState::Pressed, MouseButton::Left));
        assert!(state.scroll_by_wheel(-100.0, true));
        assert!(state.handle_cursor_moved(Some(&layout), Point::new(0.0, 50.0)));
        assert!(!state.frame_request().animation);
        assert_eq!(state.scroll_offset(), 300.0);
    }
}
