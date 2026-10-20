//! Feature-local editing intents and their caller-resolved button labels.
//!
//! These values own no widgets, core editor or window. The shell wraps them for
//! dispatch; UI controllers apply them through scoped feature/domain borrows.

use crate::localization::{Label, resolve};
use livesplit_core::Lang;

#[derive(Clone, PartialEq, Eq)]
pub(in crate::windows::splits_editor_window) enum SegmentCommand {
    SelectSegment(usize),
    SelectSegmentAdditionally(usize),
    SelectSegmentRange(usize),
    UnselectSegment(usize),
    ChooseSegmentIcon(EditorRowTarget),
    SelectGroup(usize),
    ToggleGroup(usize),
    SelectGroupRange(usize),
    CreateGroup,
    RemoveGroup,
    InsertSegmentAbove,
    InsertSegmentBelow,
    RemoveSegments,
    MoveSegmentsUp,
    MoveSegmentsDown,
}

/// A canonical core identity, deliberately separate from a visible table row.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::windows::splits_editor_window) enum EditorRowTarget {
    Segment(usize),
    Group(usize),
}

impl SegmentCommand {
    pub(in crate::windows::splits_editor_window) fn label(&self, lang: Lang) -> &'static str {
        match self {
            Self::SelectSegment(_) => "",
            Self::SelectSegmentAdditionally(_) => "",
            Self::SelectSegmentRange(_) => "",
            Self::UnselectSegment(_) => "",
            Self::ChooseSegmentIcon(_)
            | Self::SelectGroup(_)
            | Self::ToggleGroup(_)
            | Self::SelectGroupRange(_) => "",
            Self::CreateGroup => resolve(Label::CreateGroup, lang),
            Self::RemoveGroup => resolve(Label::RemoveGroup, lang),
            Self::InsertSegmentAbove => resolve(Label::InsertAbove, lang),
            Self::InsertSegmentBelow => resolve(Label::InsertBelow, lang),
            Self::RemoveSegments => resolve(Label::RemoveSegment, lang),
            Self::MoveSegmentsUp => resolve(Label::MoveUp, lang),
            Self::MoveSegmentsDown => resolve(Label::MoveDown, lang),
        }
    }
}
