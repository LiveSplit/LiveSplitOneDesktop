//! Bounded scroll destinations and reveal calculations in retained layout space.
//!
//! This module owns no input dispatch or layout mutation. Callers keep the
//! nonnegative overflow synchronized and publish a new layout origin only after
//! successfully placing the child, independently of intervening scroll requests.

use crate::{
    graphics::Rect,
    interaction::scroll::{Request, Target},
};

/// Bounded logical position and the independent origin of retained child layout.
/// Geometry changes do not publish a new layout origin: callers do that only
/// after successfully placing the child, even when several inputs precede it.
#[derive(Default)]
pub(crate) struct Axis {
    offset: f32,
    // Coordinate origin of the retained child geometry, independently of input
    // that has changed the offset since the most recent successful layout.
    layout_offset: f32,
    max_offset: f32,
}

impl Axis {
    pub(crate) fn offset(&self) -> f32 {
        self.offset
    }

    pub(crate) fn layout_offset(&self) -> f32 {
        self.layout_offset
    }

    pub(crate) fn max_offset(&self) -> f32 {
        self.max_offset
    }

    /// Publish the origin used by a successful child layout, never input alone.
    pub(crate) fn did_layout(&mut self) {
        self.layout_offset = self.offset;
    }

    /// Synchronize nonnegative overflow and retain its exact clamped position.
    /// The result reports the existing logical-pixel redraw threshold rather
    /// than whether any floating-point bit changed.
    pub(crate) fn sync_bounds(&mut self, max_offset: f32) -> bool {
        self.max_offset = max_offset;
        self.sync_offset(self.offset)
    }

    /// Adopt the clip's exact origin for layout while preserving bounded
    /// destinations for explicit scroll commands.
    pub(crate) fn adopt_native(&mut self, max_offset: f32, offset: f32) -> bool {
        self.max_offset = max_offset;
        let previous = self.offset;
        self.offset = offset;
        previous != offset
    }

    /// Synchronize a position and keep it exactly, even below the redraw
    /// threshold; the result still reports only movements above it. Bounds
    /// and scrollbar-track synchronization use this to retain exact geometry.
    /// So does the table viewport's input, which kept every movement before
    /// it stored its offsets here: deltas too small to redraw on their own
    /// still add up. `set_offset` drops such movements instead, as the
    /// vertical viewport's input does.
    pub(crate) fn sync_offset(&mut self, offset: f32) -> bool {
        let clamped = offset.clamp(0.0, self.max_offset);
        let changed = (clamped - self.offset).abs() > f32::EPSILON;
        self.offset = clamped;
        changed
    }

    /// Apply a bounded input position only when it exceeds the redraw threshold.
    pub(crate) fn set_offset(&mut self, offset: f32) -> bool {
        let clamped = offset.clamp(0.0, self.max_offset);

        if (clamped - self.offset).abs() <= f32::EPSILON {
            return false;
        }

        self.offset = clamped;
        true
    }
}

/// Logical pixels per keyboard arrow step, matching Blink's line scroll.
/// Wheel lines represent different device distances on each platform.
const KEYBOARD_LINE_DISTANCE: f32 = 40.0;

impl Target {
    /// Resolve a scroll-only destination on its axis. Key repeat measures from
    /// the outstanding destination, even before the next layout or frame.
    pub(crate) fn offset(self, base: f32, max: f32, viewport_height: f32) -> f32 {
        let page = viewport_height.max(0.0);
        match self {
            Self::DocumentStart => 0.0,
            Self::DocumentEnd => max,
            Self::LineUp | Self::LineLeft => base - KEYBOARD_LINE_DISTANCE,
            Self::LineDown | Self::LineRight => base + KEYBOARD_LINE_DISTANCE,
            Self::PageUp => base - page,
            Self::PageDown => base + page,
        }
        .clamp(0.0, max)
    }
}

/// Resolve a scroll intention in logical pixels. `max_offset` is the
/// synchronized nonnegative overflow; a page is the visible content height,
/// excluding any fixed table header. Every result stays inside those bounds.
pub(crate) fn request_offset(
    request: Request,
    offset: f32,
    max_offset: f32,
    viewport: Rect,
    layout_offset: f32,
) -> f32 {
    match request {
        Request::To(target) => target.offset(offset, max_offset, viewport.height()),
        Request::ByAndReveal { delta, rect } => {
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
            .clamp(0.0, max_offset)
        }
    }
}

/// The offset that brings the item spanning `top..bottom` into the viewport
/// spanning `viewport.0..viewport.1`, moving no further than needed. All four
/// coordinates share one logical space at `offset`. An item taller than the
/// viewport reveals its top. The result is unbounded: callers clamp it to
/// their document.
pub(crate) fn visible_offset(offset: f32, top: f32, bottom: f32, viewport: (f32, f32)) -> f32 {
    if top < viewport.0 {
        offset - (viewport.0 - top)
    } else if bottom > viewport.1 {
        offset + (bottom - viewport.1)
    } else {
        offset
    }
}

/// Like [`visible_offset`], for an item and a viewport `height` tall in the
/// coordinates of the scrolled document itself, where the viewport starts at
/// `offset`. Lists that lay their rows out in document coordinates, such as
/// popup rows, use this form: it lands on the item's `top`, or on its
/// `bottom` less the height, exactly, where translating through viewport
/// coordinates could round a fractional offset to just short of a row
/// boundary and enumerate the row before it as visible. The result is
/// unbounded: callers clamp it to their document.
pub(crate) fn visible_document_offset(offset: f32, top: f32, bottom: f32, height: f32) -> f32 {
    if top < offset {
        top
    } else if bottom > offset + height {
        bottom - height
    } else {
        offset
    }
}

#[cfg(test)]
mod tests {
    //! Pure pre-scroll caret coordinates and bounded reveal behavior, in logical
    //! pixels. Native key interpretation and window layout are outside this seam.

    use crate::{
        graphics::Rect,
        interaction::scroll::{Axis, Request, Target, request_offset, visible_document_offset},
    };

    #[test]
    fn native_elastic_origin_keeps_explicit_destinations_bounded() {
        let mut axis = Axis::default();
        assert!(axis.adopt_native(200.0, -12.0));
        axis.did_layout();

        assert_eq!(axis.layout_offset(), -12.0);
        assert!(axis.set_offset(-20.0));
        assert_eq!(axis.offset(), 0.0);
        assert_eq!(axis.layout_offset(), -12.0);

        assert!(axis.adopt_native(200.0, 212.0));
        assert!(axis.set_offset(230.0));
        assert_eq!(axis.offset(), 200.0);
    }

    #[test]
    fn page_reveal_compensates_for_the_actual_clamped_scroll() {
        let viewport = Rect::from_xywh(0.0, 10.0, 100.0, 100.0);

        for (delta, caret_y, max, expected) in [
            (100.0, 145.0, 200.0, 120.0),
            (100.0, 100.0, 70.0, 70.0),
            (-100.0, -40.0, 200.0, 0.0),
            (0.0, 111.0, 200.0, 31.0),
        ] {
            let request = Request::ByAndReveal {
                delta,
                rect: Rect::from_xywh(0.0, caret_y, 1.0, 10.0),
            };

            assert_eq!(request_offset(request, 20.0, max, viewport, 20.0), expected);
        }

        // The previous page changed the offset from 20 to 120 without a layout.
        // The second caret rectangle must compensate for both page movements.
        let request = Request::ByAndReveal {
            delta: 100.0,
            rect: Rect::from_xywh(0.0, 245.0, 1.0, 10.0),
        };

        assert_eq!(request_offset(request, 120.0, 300.0, viewport, 20.0), 220.0);
    }

    #[test]
    fn explicit_destinations_use_viewport_pages_and_stop_at_document_bounds() {
        let viewport = Rect::from_xywh(0.0, 10.0, 100.0, 100.0);

        for (target, offset, expected) in [
            (Target::DocumentStart, 120.0, 0.0),
            (Target::DocumentEnd, 120.0, 250.0),
            (Target::PageUp, 120.0, 20.0),
            (Target::PageDown, 120.0, 220.0),
            (Target::PageUp, 20.0, 0.0),
            (Target::PageDown, 220.0, 250.0),
        ] {
            assert_eq!(
                request_offset(Request::To(target), offset, 250.0, viewport, offset),
                expected
            );
        }
    }

    #[test]
    fn input_and_bounds_changes_preserve_the_last_successful_layout_origin() {
        let mut axis = Axis::default();
        assert!(!axis.sync_bounds(200.0));
        assert!(axis.set_offset(50.0));
        axis.did_layout();

        assert!(axis.set_offset(250.0));
        assert_eq!(axis.offset(), 200.0);
        assert_eq!(axis.layout_offset(), 50.0);

        assert!(axis.sync_bounds(80.0));
        assert_eq!(axis.offset(), 80.0);
        assert_eq!(axis.layout_offset(), 50.0);

        axis.did_layout();
        assert!(axis.set_offset(-10.0));
        assert_eq!(axis.offset(), 0.0);
        assert_eq!(axis.layout_offset(), 80.0);
    }

    #[test]
    fn synchronization_preserves_subthreshold_positions_without_requesting_redraw() {
        // Below one, half EPSILON is representable and remains below the
        // existing input/redraw threshold. Synchronization must still store it.
        const SUBTHRESHOLD_CHANGE: f32 = f32::EPSILON * 0.5;

        let mut axis = Axis::default();
        axis.sync_bounds(2.0);
        assert!(axis.set_offset(1.0));

        let nearby = 1.0 - SUBTHRESHOLD_CHANGE;
        assert!(!axis.set_offset(nearby));
        assert_eq!(axis.offset(), 1.0);

        assert!(!axis.sync_offset(nearby));
        assert_eq!(axis.offset(), nearby);

        let smaller_bound = nearby - SUBTHRESHOLD_CHANGE;
        assert!(!axis.sync_bounds(smaller_bound));
        assert_eq!(axis.offset(), smaller_bound);
        assert_eq!(axis.max_offset(), smaller_bound);
    }

    #[test]
    fn document_reveals_land_exactly_on_row_edges_from_fractional_offsets() {
        // 32-pixel rows in a 320-pixel viewport scrolled to 0.1: the row
        // ending at 352 is cut off and needs the offset 352 - 320 = 32
        // exactly, which `0.1 + (352 - 320.1)` misses slightly in f32.
        assert_eq!(visible_document_offset(0.1, 320.0, 352.0, 320.0), 32.0);
        // A row above the viewport is revealed at its top.
        assert_eq!(visible_document_offset(32.1, 0.0, 32.0, 320.0), 0.0);
        // A visible row keeps the offset.
        assert_eq!(visible_document_offset(0.1, 32.0, 64.0, 320.0), 0.1);
    }
}
