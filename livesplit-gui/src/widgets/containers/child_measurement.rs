//! Cached measurement inputs shared by the flex and table layout engines.
//!
//! Each entry pairs a child's last available width with its resulting size. Cache
//! hits must remeasure at that width to notice content changes even when placement
//! keys match. The engines own those keys and output geometry; this module neither
//! places widgets nor mutates cached inputs while calling child measurement.

use crate::{
    FontContext, GuiResult,
    widgets::{Widget, WidgetMeasure},
};

use crate::widgets::containers::geometry::widget_measure_matches;

#[derive(Clone, Copy, Default)]
pub(crate) struct ChildMeasurement {
    available_width: f32,
    measure: WidgetMeasure,
}

impl ChildMeasurement {
    pub(crate) fn new(available_width: f32, measure: WidgetMeasure) -> Self {
        Self {
            available_width,
            measure,
        }
    }
}

/// Borrow saved inputs instead of allocating validation snapshots. A changed
/// child short-circuits at the same point as an error; neither publishes new
/// cache contents. Engines replace the inputs only after successful recomputation.
pub(crate) fn child_measurements_match<Message>(
    cached: &[ChildMeasurement],
    children: &mut [Box<dyn Widget<Message>>],
    fonts: &FontContext,
) -> GuiResult<bool> {
    if cached.len() != children.len() {
        return Ok(false);
    }

    for (child, cached) in children.iter_mut().zip(cached) {
        if !widget_measure_matches(
            child.measure(fonts, cached.available_width)?,
            cached.measure,
        ) {
            return Ok(false);
        }
    }

    Ok(true)
}
