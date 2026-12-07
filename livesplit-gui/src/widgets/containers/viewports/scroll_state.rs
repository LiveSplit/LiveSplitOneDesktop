//! Shared vertical scroll bounds and scrollbar interactions for form viewports.
//!
//! Callers own layout and gesture targeting. Explicit destinations remain
//! bounded while native elastic samples may move beyond the document. Pointer
//! coordinates and wheel pixels are already in logical window units.

use crate::{
    FrameRequest, ScrollFrame,
    graphics::{Point, Rect},
    host::scroll::{Binding, NativeScrollbars},
    interaction::{
        events::{ElementState, MouseButton, MouseScrollDelta, ScrollSource},
        scroll::{Axis, Glide, visible_offset, wheel},
    },
    widgets::{ScrollRequest, ScrollablePanelLayout, containers::viewports::scrollbar::Press},
};
use std::time::Instant;

pub(crate) use crate::interaction::scroll::request_offset as scroll_request_offset;

/// Logical pixels represented by one wheel line in continuous scroll areas,
/// as the platform's wheel policy chooses it (see `interaction::scroll::wheel`).
/// Discrete consumers use the same distance to accumulate trackpad pixels into
/// steps, keeping scrolling independent of device DPI and event frequency.
pub const SCROLL_LINE_DISTANCE: f32 = wheel::LINE_DISTANCE;

pub struct ScrollState {
    cursor_position: Point,
    position: Axis,
    native: Binding,
    scrollbar_drag: Option<f32>,
    // Wheel and keyboard scrolling share one target and one frame request.
    glide: Glide,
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

    /// Advance the scroll animation to the frame at `now`. Returns whether the
    /// offset changed.
    pub(crate) fn advance_glide(&mut self, now: Instant) -> bool {
        self.glide
            .advance(now, self.position.offset(), self.position.max_offset())
            .is_some_and(|offset| self.position.sync_offset(offset))
    }

    /// Stop retained scrolling at its current position when a pointer press
    /// takes over. The same geometry must remain available for release.
    pub(crate) fn cancel_glide(&mut self) {
        self.glide.cancel();
    }

    pub(crate) fn is_native(&self) -> bool {
        self.native.is_native()
    }

    pub(crate) fn scrollbars(&self) -> Option<NativeScrollbars> {
        self.native.scrollbars()
    }

    pub(crate) fn set_visible_clip(&self, clip: Rect) {
        self.native.set_clip(clip);
    }

    pub(crate) fn sync_layout(
        &mut self,
        frame: Rect,
        viewport: Rect,
        document_height: f32,
        max_scroll_offset: f32,
    ) -> bool {
        if let Some(origin) = self.native.synchronize(
            frame,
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
        self.cancel_glide();
        self.position.set_offset(scroll_offset)
    }

    /// Animate scroll-only keys. A caret reveal still uses its retained layout
    /// immediately so navigation or selection never leaves the caret offscreen.
    pub(crate) fn apply_request(
        &mut self,
        request: ScrollRequest,
        viewport: Rect,
        animate: bool,
    ) -> bool {
        if request.is_horizontal() {
            return false;
        }
        if animate && let ScrollRequest::To(target) = request {
            return self.glide.keyboard(
                target,
                self.position.offset(),
                self.position.max_offset(),
                viewport.height(),
            );
        }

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
        layout: Option<&ScrollablePanelLayout>,
        position: Point,
    ) -> bool {
        self.cursor_position = position;

        let Some((bar, grab)) = layout
            .and_then(|layout| layout.scrollbar)
            .zip(self.scrollbar_drag)
        else {
            return false;
        };
        self.drag_to(bar.offset_for_drag(position.y, grab))
    }

    fn drag_to(&mut self, offset: f32) -> bool {
        // The pointer owns the offset even if wheel input started a glide
        // after the drag began.
        self.glide.cancel();
        self.position.set_offset(offset)
    }

    fn press(&mut self, press: Press) -> bool {
        self.glide.cancel();
        match press {
            Press::Grab(grab) => {
                self.scrollbar_drag = Some(grab);
                true
            }
            Press::Jump(offset) => self.position.sync_offset(offset),
        }
    }

    pub(crate) fn end_drag(&mut self) -> bool {
        self.scrollbar_drag.take().is_some()
    }

    pub fn handle_mouse_input(
        &mut self,
        layout: Option<&ScrollablePanelLayout>,
        state: ElementState,
        button: MouseButton,
    ) -> bool {
        if button != MouseButton::Left {
            return false;
        }
        match state {
            ElementState::Pressed => layout
                .and_then(|layout| layout.scrollbar)
                .and_then(|bar| bar.press(self.cursor_position))
                .is_some_and(|press| self.press(press)),
            ElementState::Released => self.end_drag(),
        }
    }

    /// Scroll for a wheel event. With `glide` set (the style's resolved
    /// policy), whole wheel notches glide on the following frames (see
    /// `interaction::scroll::wheel`); everything else lands at once.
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
        graphics::Rect,
        interaction::{
            events::{MouseScrollDelta, ScrollSource},
            scroll::{Request, Target},
        },
        widgets::containers::viewports::{scroll_state::ScrollState, scrollbar::Press},
    };
    use dpi::PhysicalPosition;
    use std::time::{Duration, Instant};

    // Half EPSILON below one is representable, while remaining below the
    // existing logical-pixel threshold used by interaction redraw decisions.
    const INITIAL_OFFSET: f32 = 1.0;
    const SUBTHRESHOLD_CHANGE: f32 = f32::EPSILON * 0.5;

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
        let destination = INITIAL_OFFSET - SUBTHRESHOLD_CHANGE;
        assert!(!state.press(Press::Jump(destination)));
        assert_eq!(state.scroll_offset(), destination);
    }

    #[test]
    fn thumb_drag_ignores_a_subthreshold_position() {
        let mut state = state_at_initial_offset();
        assert!(state.press(Press::Grab(0.0)));
        assert!(!state.drag_to(INITIAL_OFFSET - SUBTHRESHOLD_CHANGE));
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
    fn keyboard_pages_retarget_from_the_destination_and_caret_reveals_interrupt() {
        let start = Instant::now();
        let duration = Duration::from_millis(150);
        let viewport = Rect::from_wh(200.0, 100.0);
        let mut state = ScrollState::new();
        state.sync_bounds(500.0);
        let down = Request::To(Target::PageDown);

        assert!(state.apply_request(down, viewport, true));
        assert!(state.apply_request(down, viewport, true));
        assert_eq!(state.scroll_offset(), 0.0);
        assert!(state.frame_request().animation);
        state.advance_glide(start);
        state.advance_glide(start + duration / 2);
        assert!((state.scroll_offset() - 100.0).abs() < 0.1);

        // A reversal lands one page back from the queued end, regardless of
        // where the frame clock was when the new key arrived.
        assert!(state.apply_request(Request::To(Target::PageUp), viewport, true));
        state.advance_glide(start + duration / 2);
        state.advance_glide(start + duration * 2);
        assert_eq!(state.scroll_offset(), 100.0);
        assert!(!state.frame_request().animation);

        assert!(state.apply_request(down, viewport, true));
        state.did_layout();
        state.apply_request(
            Request::ByAndReveal {
                delta: 0.0,
                rect: viewport,
            },
            viewport,
            true,
        );
        assert_eq!(state.scroll_offset(), 100.0);
        assert!(!state.frame_request().animation);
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
        assert!(state.press(Press::Grab(0.0)));
        assert!(state.scroll_by_wheel(-100.0, true));
        assert!(state.drag_to(300.0));
        assert!(!state.frame_request().animation);
        assert_eq!(state.scroll_offset(), 300.0);
    }
}
