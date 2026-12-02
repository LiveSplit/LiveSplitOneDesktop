//! Visual runs within provisional text. The platform supplies ordered,
//! nonoverlapping ranges; the editor keeps these apart from the selection
//! that a text service may leave collapsed while choosing a different clause.

use crate::graphics::Color;
use std::ops::Range;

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
