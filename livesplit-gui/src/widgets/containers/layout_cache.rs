//! Shared validity and measurement inputs for container layout caches.
//!
//! Engines retain their own geometry and placement-specific keys. They publish
//! inputs only after producing complete geometry with one measurement per child.
//! Missing inputs mean recomputation is required; invalidation deliberately leaves
//! the engine's last completed geometry available for painting after an error.

use skia_safe::Rect;

use crate::{
    FontContext, GuiResult,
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

impl<Key> LayoutCache<Key> {
    /// Bounds/count/key mismatches skip validation of stale measurement inputs.
    /// A matching key still remeasures children, borrowing all saved inputs.
    /// Errors propagate without changing validity so retry policy stays with the
    /// engine; key comparison must inspect children without changing ownership.
    pub(crate) fn matches<Message>(
        &self,
        children: &mut [Box<dyn Widget<Message>>],
        fonts: &FontContext,
        rect: Rect,
        key_matches: impl FnOnce(&Key, &[Box<dyn Widget<Message>>]) -> bool,
    ) -> GuiResult<bool> {
        let Some(inputs) = &self.inputs else {
            return Ok(false);
        };

        if !rect_matches(inputs.rect, rect)
            || inputs.children.len() != children.len()
            || !key_matches(&inputs.key, children)
        {
            return Ok(false);
        }

        child_measurements_match(&inputs.children, children, fonts)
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
