//! Shared validity and measurement inputs for container layout caches.
//!
//! Engines retain their own geometry and placement-specific keys. They publish
//! inputs only after producing complete geometry with one measurement per child.
//! Missing inputs mean recomputation is required; invalidation deliberately leaves
//! the engine's last completed geometry available for painting after an error.
//!
//! Bounds that keep their size but move are reused by translation. A scrolled
//! viewport lays its content out one scroll offset further every frame; without
//! this, every container below it rebuilt its flex tree on each scrolled pixel,
//! which made long settings lists stutter while scrolling.

use crate::{
    FontContext, GuiResult,
    graphics::Rect,
    widgets::{
        Widget,
        containers::layout::{
            child_measurement::{ChildMeasurement, child_measurements_match},
            geometry::rect_matches,
        },
    },
};

pub(crate) struct LayoutCache<Key> {
    inputs: Option<LayoutInputs<Key>>,
}

struct LayoutInputs<Key> {
    rect: Rect,
    key: Key,
    children: Vec<ChildMeasurement>,
    /// The largest horizontal and vertical coordinate magnitudes the bounds
    /// had since the geometry was computed. Rounding from translating edges
    /// at those magnitudes stays in the sizes after the bounds move back to
    /// smaller coordinates.
    magnitude: (f32, f32),
}

impl<Key> Default for LayoutCache<Key> {
    fn default() -> Self {
        Self { inputs: None }
    }
}

/// How an engine may reuse its last completed geometry for new bounds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum LayoutReuse {
    /// The size, key or a child's measurement changed: compute again.
    Recompute,
    /// Identical bounds: the cached geometry applies unchanged.
    Unchanged,
    /// The same size at another origin: shift the cached geometry by this
    /// offset. The cache already records the new bounds.
    Moved { dx: f32, dy: f32 },
}

impl LayoutReuse {
    /// Shift cached rectangles for a [`LayoutReuse::Moved`] result; the other
    /// results leave them alone.
    pub(crate) fn apply(self, rects: &mut [Rect]) {
        if let Self::Moved { dx, dy } = self {
            for rect in rects {
                rect.offset((dx, dy));
            }
        }
    }
}

/// How many units in the last place of an axis's largest coordinate its
/// size may differ by and still count as the same size.
///
/// Moving a rectangle by a fractional scroll offset changes the last bits of
/// its computed width or height (`bottom - top` is recomputed after both
/// edges move, often through a few nested containers), so exact equality
/// would miss most scrolled frames. Each translated edge rounds once per
/// addition, and the cached and new rectangle each carry that error, so a
/// handful of units of the largest coordinate involved covers it. That
/// includes coordinates the bounds had earlier ([`LayoutInputs::magnitude`]):
/// a row scrolled far down and back keeps the rounding of the far position.
///
/// Each axis has its own tolerance, from its own coordinates. A row far down
/// a long list has large vertical but small horizontal coordinates, so a real
/// change of its width (100 to 99.998 pixels, which can change a line wrap)
/// is not mistaken for vertical rounding. A fixed tolerance in pixels would
/// not do: it accepts tiny resizes that change the layout at small
/// coordinates and rejects real rounding at large ones. The reused geometry
/// keeps its exact cached sizes.
const MOVED_SIZE_ULPS: f32 = 8.0;

/// The largest horizontal and vertical coordinate magnitudes of `rect`.
fn edge_magnitude(rect: Rect) -> (f32, f32) {
    (
        rect.left.abs().max(rect.right.abs()),
        rect.top.abs().max(rect.bottom.abs()),
    )
}

/// Whether a size changed from `old` to `new` only by translation rounding
/// at coordinates up to `magnitude`; see [`MOVED_SIZE_ULPS`].
fn same_size(old: f32, new: f32, magnitude: f32) -> bool {
    (old - new).abs() <= MOVED_SIZE_ULPS * f32::EPSILON * magnitude
}

impl<Key> LayoutCache<Key> {
    /// Bounds/count/key mismatches skip validation of stale measurement inputs.
    /// A matching key still remeasures children, borrowing all saved inputs.
    /// Errors propagate without changing validity so retry policy stays with the
    /// engine; key comparison must inspect children without changing ownership.
    ///
    /// A [`LayoutReuse::Moved`] result records the moved bounds, so the engine
    /// must apply the offset to all of its cached geometry before lending it.
    pub(crate) fn reuse<Message>(
        &mut self,
        children: &mut [Box<dyn Widget<Message>>],
        fonts: &FontContext,
        rect: Rect,
        key_matches: impl FnOnce(&Key, &[Box<dyn Widget<Message>>]) -> bool,
    ) -> GuiResult<LayoutReuse> {
        let Some(inputs) = &mut self.inputs else {
            return Ok(LayoutReuse::Recompute);
        };

        let (old_x, old_y) = edge_magnitude(inputs.rect);
        let (new_x, new_y) = edge_magnitude(rect);
        let magnitude = (
            inputs.magnitude.0.max(old_x).max(new_x),
            inputs.magnitude.1.max(old_y).max(new_y),
        );
        let reuse = if rect_matches(inputs.rect, rect) {
            LayoutReuse::Unchanged
        } else if same_size(inputs.rect.width(), rect.width(), magnitude.0)
            && same_size(inputs.rect.height(), rect.height(), magnitude.1)
        {
            LayoutReuse::Moved {
                dx: rect.left - inputs.rect.left,
                dy: rect.top - inputs.rect.top,
            }
        } else {
            return Ok(LayoutReuse::Recompute);
        };

        if inputs.children.len() != children.len()
            || !key_matches(&inputs.key, children)
            || !child_measurements_match(&inputs.children, children, fonts)?
        {
            return Ok(LayoutReuse::Recompute);
        }

        if let LayoutReuse::Moved { dx, dy } = reuse {
            // Keep the cached size so repeated moves cannot accumulate the
            // tolerated difference into a real size change.
            inputs.rect.offset((dx, dy));
            inputs.magnitude = magnitude;
        }

        Ok(reuse)
    }

    /// The bounds of the last completed computation, if it is still valid.
    pub(crate) fn bounds(&self) -> Option<Rect> {
        self.inputs.as_ref().map(|inputs| inputs.rect)
    }

    /// Publish only after geometry and all inputs have been computed successfully.
    /// Moving the input vectors avoids snapshots on both hits and misses.
    pub(crate) fn publish(&mut self, rect: Rect, key: Key, children: Vec<ChildMeasurement>) {
        self.inputs = Some(LayoutInputs {
            rect,
            magnitude: edge_magnitude(rect),
            key,
            children,
        });
    }

    /// An engine computation failure can forbid reuse without discarding its
    /// last completed rectangles. No child callback runs during invalidation.
    pub(crate) fn invalidate(&mut self) {
        self.inputs = None;
    }
}

#[cfg(test)]
mod tests {
    use crate::{graphics::text::FontMgr, widgets::containers::layout::cache::*};
    use std::assert_matches;

    #[track_caller]
    fn reuse_after(cached: Rect, rect: Rect) -> LayoutReuse {
        let mut cache = LayoutCache::default();
        cache.publish(cached, (), Vec::new());
        let mut children: Vec<Box<dyn Widget<()>>> = Vec::new();
        cache
            .reuse(
                &mut children,
                &FontContext::new(FontMgr::new()),
                rect,
                |_, _| true,
            )
            .expect("no child is measured")
    }

    #[test]
    fn scrolled_bounds_are_moved_despite_rounding_in_their_size() {
        let cached = Rect::new(10.25, 3.5, 410.75, 43.5);

        // Scroll offsets applied through two nested containers, as a scrolled
        // list lays out its rows; each addition rounds both edges.
        for offset in [0.1_f32, 0.3, 1.7, 33.33, 1234.567] {
            let shift = |edge: f32| (edge + offset) - offset / 3.0 + offset / 3.0;
            let moved = Rect::new(
                shift(cached.left),
                shift(cached.top),
                shift(cached.right),
                shift(cached.bottom),
            );

            assert_matches!(
                reuse_after(cached, moved),
                LayoutReuse::Moved { .. },
                "{offset}"
            );
        }
    }

    #[test]
    fn resizes_too_small_to_see_still_lay_out_again() {
        // Two 50-pixel children fit a wrapping row 100 pixels wide, but not
        // one a few thousandths narrower: at the origin, far down a long
        // list, and far to the left of it.
        for origin in [0.0_f32, 4096.0, -4096.0] {
            let cached = Rect::new(0.0, origin, 100.0, origin + 20.0);

            assert_eq!(
                reuse_after(cached, Rect::new(0.0, origin, 99.998, origin + 20.0)),
                LayoutReuse::Recompute,
                "{origin}"
            );
            assert_eq!(
                reuse_after(cached, Rect::new(5.0, origin + 7.0, 104.998, origin + 27.0)),
                LayoutReuse::Recompute,
                "{origin}"
            );
        }
    }

    #[test]
    fn rounding_from_far_down_a_list_is_still_tolerated_back_at_the_top() {
        // A row laid out once and then scrolled through: by a third of a
        // pixel, by 8000 pixels more, and again by the same offset. Each
        // rectangle is what its parent computes, edge by edge.
        let fonts = FontContext::new(FontMgr::new());
        let mut cache = LayoutCache::default();
        let row = |offset: f32| Rect::new(0.0, 8190.0 - offset, 600.0, 8230.0 - offset);
        cache.publish(row(0.0), (), Vec::new());
        let mut children: Vec<Box<dyn Widget<()>>> = Vec::new();

        for offset in [1.0 / 3.0, 8000.0 + 1.0 / 3.0, 8000.0 + 1.0 / 3.0] {
            let reuse = cache
                .reuse(&mut children, &fonts, row(offset), |_, _| true)
                .expect("no child is measured");
            assert_ne!(reuse, LayoutReuse::Recompute, "{offset}");
        }
    }
}
