//! Visual runs within provisional text. The platform supplies ordered,
//! nonoverlapping ranges; the editor keeps these apart from the selection
//! that a text service may leave collapsed while choosing a different clause.

use crate::graphics::Color;
use std::ops::Range;

/// Position in preedit UTF-8 bytes. A native document uses the field's own
/// caret. Event-based input methods can supply their own visual cursor range.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Cursor {
    Caret(usize),
    Hint(usize, usize),
}

impl Cursor {
    pub(crate) fn offset(self) -> usize {
        match self {
            Self::Caret(at) | Self::Hint(at, _) => at,
        }
    }

    pub(crate) fn hint(self) -> Option<(usize, usize)> {
        match self {
            Self::Caret(_) => None,
            Self::Hint(start, end) => Some((start, end)),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Clause {
    /// UTF-8 bytes within the preedit once projected into the field.
    pub(crate) range: Range<usize>,
    pub(crate) style: ClauseStyle,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct ClauseStyle {
    pub(crate) underline: Underline,
    pub(crate) bold: bool,
    pub(crate) target: bool,
    pub(crate) text: Option<Color>,
    pub(crate) background: Option<Color>,
    pub(crate) line: Option<Color>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[cfg_attr(
    not(win32_backend),
    expect(
        dead_code,
        reason = "only Windows currently supplies native underline patterns"
    )
)]
pub(crate) enum Underline {
    None,
    Solid,
    Dot,
    Dash,
    Wave,
}
