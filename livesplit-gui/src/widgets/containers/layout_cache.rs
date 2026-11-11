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
        containers::{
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

/// Largest size difference, in logical pixels, still treated as the same size
/// when bounds move. Moving a rectangle by a fractional scroll offset changes
/// the last bits of its computed width and height (`bottom - top` is
/// recomputed after both edges move), so exact equality would miss most
/// scrolled frames. A thousandth of a logical pixel is far below anything a
/// display can show, and the reused geometry keeps its exact cached sizes.
const MOVED_SIZE_TOLERANCE: f32 = 1.0 / 1024.0;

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

        let reuse = if rect_matches(inputs.rect, rect) {
            LayoutReuse::Unchanged
        } else if (inputs.rect.width() - rect.width()).abs() <= MOVED_SIZE_TOLERANCE
            && (inputs.rect.height() - rect.height()).abs() <= MOVED_SIZE_TOLERANCE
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
