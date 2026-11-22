//! Resolved motion policy for application controls, independent of OS queries.
//!
//! The application supplies this preference to style factories. Essential timer
//! updates and document-authored animation remain the responsibility of their
//! renderers; reducing decorative control motion must not stop a running timer.

use std::time::Duration;

/// Whether nonessential transitions should animate or immediately reach their end.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Motion {
    #[default]
    Full,
    Reduced,
}

impl Motion {
    /// Resolve a decorative transition without changing its final state.
    pub fn duration(self, normal: Duration) -> Duration {
        match self {
            Self::Full => normal,
            Self::Reduced => Duration::ZERO,
        }
    }
}
