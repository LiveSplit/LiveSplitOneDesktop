//! Dropdown measurement reuse and bounded visible paragraph retention.
//!
//! The opener's labels and row style stay immutable for a popup's lifetime.
//! Callers key geometry by width, scrollbar inset, row count and font resources;
//! measurement callbacks must not reenter this UI-thread-owned cache. No borrow
//! is held during measurement. Input state, scrolling and native windows belong
//! to the popup; only paragraphs intersecting its viewport remain retained.
//! Unlike mutable container children, these captured rows need no per-use
//! remeasurement to validate their cached bounds.

use crate::{
    FontContext,
    graphics::{
        Color,
        text::{LayoutFonts, Paragraph},
    },
};
use std::{
    cell::{Ref, RefCell},
    ops::Range,
};

/// Geometry inputs not fixed by the popup's immutable opening request, in logical
/// pixels. Paint measurements already receive content width, so their inset is zero.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Key {
    pub width: f32,
    pub scrollbar_margin: f32,
    pub scrollbar_width: f32,
    pub item_count: usize,
}

/// Cumulative row geometry, independent of the current scroll position. Callers
/// supply nonnegative heights and ascending tops in the same order as the labels.
pub(crate) struct RowMetrics {
    pub item_tops: Vec<f32>,
    pub item_heights: Vec<f32>,
    pub total_height: f32,
    pub viewport_height: f32,
}

impl RowMetrics {
    /// Find intersecting rows without scanning an entire font catalog on paint.
    /// The popup still applies its ordinary clipping check to the returned rows.
    pub(crate) fn visible_rows(&self, scroll_offset: f32, viewport_height: f32) -> Range<usize> {
        let first = self
            .item_tops
            .partition_point(|top| *top <= scroll_offset)
            .saturating_sub(1);
        let end = self
            .item_tops
            .partition_point(|top| *top < scroll_offset + viewport_height);
        first.min(end)..end
    }
}

/// Complete derived data for one open popup, kept together behind one allocation.
/// Selection and scrolling stay outside this storage so refreshing cannot edit them.
#[derive(Default)]
pub(crate) struct State {
    pub measurements: Measurements,
    pub paint_measurements: Measurements,
    pub visible_paragraphs: VisibleParagraphs,
}

/// Retain one row geometry snapshot for a specific width and font-resource domain.
#[derive(Default)]
pub(crate) struct Measurements {
    value: RefCell<Option<Measured>>,
}

struct Measured {
    key: Key,
    fonts: Option<LayoutFonts>,
    metrics: RowMetrics,
}

impl Measurements {
    /// Validate without walking labels or copying row geometry. Publish only a
    /// complete measurement, with no cache borrow spanning paragraph construction.
    pub(crate) fn get(
        &self,
        fonts: Option<&FontContext>,
        key: Key,
        measure: impl FnOnce() -> RowMetrics,
    ) -> Ref<'_, RowMetrics> {
        let reuse = self
            .value
            .borrow()
            .as_ref()
            .is_some_and(|value| value.key == key && same_fonts(value.fonts.as_ref(), fonts));

        if !reuse {
            let metrics = measure();
            *self.value.borrow_mut() = Some(Measured {
                key,
                fonts: fonts.map(LayoutFonts::new),
                metrics,
            });
        }

        Ref::map(self.value.borrow(), |value| {
            &value
                .as_ref()
                .expect("a cache hit or completed measurement provides row geometry")
                .metrics
        })
    }
}

/// Paragraphs for the currently intersecting rows, never the entire catalog.
#[derive(Default)]
pub(crate) struct VisibleParagraphs {
    // Release native paragraphs before the font resources retained for them.
    rows: Vec<(usize, Color, Paragraph)>,
    inputs: Option<(LayoutFonts, f32)>,
}

impl VisibleParagraphs {
    /// Evict off-screen paragraphs before adding newly visible labels. The
    /// capped nominal-row viewport permits at most one extra partial row.
    /// Call before each paint pass, then look up only its visible rows. Retaining
    /// the entire catalog's native paragraphs would make memory grow with it.
    pub(crate) fn prepare(&mut self, fonts: &FontContext, text_width: f32, visible: Range<usize>) {
        let reuse = self
            .inputs
            .as_ref()
            .is_some_and(|(cached, width)| cached.matches(fonts) && *width == text_width);

        if !reuse {
            self.rows.clear();
            self.inputs = Some((LayoutFonts::new(fonts), text_width));
        }

        self.rows.retain(|(index, _, _)| visible.contains(index));
    }

    /// Existing visible rows paint without allocation or paragraph reconstruction;
    /// only a changed viewport, width or font resource creates fresh paragraphs.
    pub(crate) fn get(
        &mut self,
        index: usize,
        color: Color,
        build: impl FnOnce() -> Paragraph,
    ) -> &Paragraph {
        if let Some(position) = self.rows.iter().position(|(row, _, _)| *row == index) {
            if self.rows[position].1 != color {
                // Highlight changes affect at most the old and new active rows.
                // Reuse every other paragraph; steady paint still allocates none.
                self.rows[position] = (index, color, build());
            }

            return &self.rows[position].2;
        }

        self.rows.push((index, color, build()));
        &self
            .rows
            .last()
            .expect("inserting a visible row leaves a retained paragraph")
            .2
    }

    #[cfg(test)]
    pub(crate) fn retained_rows(&self) -> usize {
        self.rows.len()
    }
}

fn same_fonts(cached: Option<&LayoutFonts>, fonts: Option<&FontContext>) -> bool {
    match (cached, fonts) {
        (Some(cached), Some(fonts)) => cached.matches(fonts),
        (None, None) => true,
        _ => false,
    }
}
