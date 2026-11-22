//! Tooltip appearance data shared by theme factories and controls.
//!
//! This module owns data and pure data operations, not palette selection, rendering
//! or interaction. Callers supply these values explicitly; this vocabulary must
//! remain independent of theme policy and concrete widgets or text fields.

use crate::graphics::{Color, Point};
use std::time::{Duration, Instant};

/// Whether explanatory help follows the originating runtime's system timing or
/// a caller-selected interval. Paint styles retain policy, never an OS snapshot.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TooltipDelay {
    /// Resolve the current cached OS interval through the supplied popup handle.
    System,
    /// Keep this interval across OS preference changes; zero means immediate.
    Fixed(Duration),
}

impl TooltipDelay {
    pub(crate) fn resolve(self, system: Duration) -> Duration {
        match self {
            Self::System => system,
            Self::Fixed(delay) => delay,
        }
    }

    /// An unrepresentable caller interval leaves help idle instead of panicking
    /// or manufacturing a past deadline that repeatedly wakes the event loop.
    pub(crate) fn deadline(self, started: Instant, system: Duration) -> Option<Instant> {
        started.checked_add(self.resolve(system))
    }
}

#[derive(Clone, PartialEq)]
pub struct TooltipStyle {
    pub delay: TooltipDelay,
    pub font_size: f32,
    pub font_families: &'static [&'static str],
    pub max_width: f32,
    pub padding_x: f32,
    pub padding_y: f32,
    pub offset_y: f32,
    pub border_radius: f32,
    pub border_width: f32,
    pub background: Color,
    pub border: Color,
    pub text: Color,
    pub shadow_color: Color,
    pub shadow_offset: Point,
}

impl TooltipStyle {
    /// Identify an icon-only action as soon as it is hovered. A text-labelled
    /// control can keep the caller's normal delay because its tooltip supplies
    /// extra explanation rather than the action's otherwise invisible name.
    pub fn for_icon(mut self) -> Self {
        self.delay = TooltipDelay::Fixed(Duration::ZERO);
        self
    }
}
