//! Existing dropdown-setting label and value/index mappings.
//!
//! Rows build controls and bindings consume selections; this module owns neither
//! widget state nor apply workflows. Preserve the existing variant/index order
//! and caller-selected language, including out-of-range and mismatched-value cases.

use super::{
    Accuracy, Alignment, ColumnKind, ColumnStartWith, ColumnUpdateTrigger, ColumnUpdateWith,
    DigitsFormat, IconDisplayMode, Label, Lang, LayoutDirection, SubsplitDisplayMode, TimingMethod,
    Value, tr,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::windows) enum DropdownSettingKind {
    IconDisplayMode,
    SubsplitDisplayMode,
    LayoutDirection,
    Alignment,
    Accuracy,
    DigitsFormat,
    OptionalTimingMethod,
    ColumnKind,
    ColumnStartWith,
    ColumnUpdateWith,
    ColumnUpdateTrigger,
}

impl DropdownSettingKind {
    pub(super) fn labels(self, lang: Option<Lang>) -> Vec<&'static str> {
        match self {
            Self::IconDisplayMode => vec![
                tr(Label::IconDisplayModeHidden, lang),
                tr(Label::IconDisplayModeBothRows, lang),
                tr(Label::IconDisplayModeFirstRow, lang),
            ],
            Self::LayoutDirection => vec![tr(Label::Vertical, lang), tr(Label::Horizontal, lang)],
            Self::Alignment => vec![
                tr(Label::Auto, lang),
                tr(Label::Left, lang),
                tr(Label::Center, lang),
            ],
            Self::Accuracy => vec![
                tr(Label::Seconds, lang),
                tr(Label::Tenths, lang),
                tr(Label::Hundredths, lang),
                tr(Label::Milliseconds, lang),
            ],
            Self::DigitsFormat => vec!["1", "01", "0:01", "00:01", "0:00:01", "00:00:01"],
            Self::OptionalTimingMethod => vec![
                tr(Label::Automatic, lang),
                tr(Label::RealTime, lang),
                tr(Label::GameTime, lang),
            ],
            Self::SubsplitDisplayMode => vec![
                tr(Label::SubsplitDisplayModeFlat, lang),
                tr(Label::SubsplitDisplayModeCurrentGroupExpanded, lang),
                tr(Label::SubsplitDisplayModeAllGroupsExpanded, lang),
            ],
            Self::ColumnKind => vec![tr(Label::Time, lang), tr(Label::Variable, lang)],
            Self::ColumnStartWith => vec![
                tr(Label::Empty, lang),
                tr(Label::ComparisonTime, lang),
                tr(Label::ComparisonSegmentTime, lang),
                tr(Label::PossibleTimeSave, lang),
            ],
            Self::ColumnUpdateWith => vec![
                tr(Label::DontUpdate, lang),
                tr(Label::SplitTime, lang),
                tr(Label::Delta, lang),
                tr(Label::DeltaOrSplitTime, lang),
                tr(Label::SegmentTime, lang),
                tr(Label::SegmentDelta, lang),
                tr(Label::SegmentDeltaOrSegmentTime, lang),
            ],
            Self::ColumnUpdateTrigger => vec![
                tr(Label::OnStartingSegment, lang),
                tr(Label::Contextual, lang),
                tr(Label::OnEndingSegment, lang),
            ],
        }
    }

    pub(super) const fn selected_index(self, value: &Value) -> Option<usize> {
        match (self, value) {
            (Self::IconDisplayMode, Value::IconDisplayMode(mode)) => Some(match mode {
                IconDisplayMode::Hidden => 0,
                IconDisplayMode::BothRows => 1,
                IconDisplayMode::FirstRow => 2,
            }),
            (Self::LayoutDirection, Value::LayoutDirection(LayoutDirection::Vertical)) => Some(0),
            (Self::LayoutDirection, Value::LayoutDirection(LayoutDirection::Horizontal)) => Some(1),
            (Self::Alignment, Value::Alignment(Alignment::Auto)) => Some(0),
            (Self::Alignment, Value::Alignment(Alignment::Left)) => Some(1),
            (Self::Alignment, Value::Alignment(Alignment::Center)) => Some(2),
            (Self::Accuracy, Value::Accuracy(Accuracy::Seconds)) => Some(0),
            (Self::Accuracy, Value::Accuracy(Accuracy::Tenths)) => Some(1),
            (Self::Accuracy, Value::Accuracy(Accuracy::Hundredths)) => Some(2),
            (Self::Accuracy, Value::Accuracy(Accuracy::Milliseconds)) => Some(3),
            (Self::DigitsFormat, Value::DigitsFormat(DigitsFormat::SingleDigitSeconds)) => Some(0),
            (Self::DigitsFormat, Value::DigitsFormat(DigitsFormat::DoubleDigitSeconds)) => Some(1),
            (Self::DigitsFormat, Value::DigitsFormat(DigitsFormat::SingleDigitMinutes)) => Some(2),
            (Self::DigitsFormat, Value::DigitsFormat(DigitsFormat::DoubleDigitMinutes)) => Some(3),
            (Self::DigitsFormat, Value::DigitsFormat(DigitsFormat::SingleDigitHours)) => Some(4),
            (Self::DigitsFormat, Value::DigitsFormat(DigitsFormat::DoubleDigitHours)) => Some(5),
            (Self::OptionalTimingMethod, Value::OptionalTimingMethod(None)) => Some(0),
            (
                Self::OptionalTimingMethod,
                Value::OptionalTimingMethod(Some(TimingMethod::RealTime)),
            ) => Some(1),
            (
                Self::OptionalTimingMethod,
                Value::OptionalTimingMethod(Some(TimingMethod::GameTime)),
            ) => Some(2),
            (Self::SubsplitDisplayMode, Value::SubsplitDisplayMode(SubsplitDisplayMode::Flat)) => {
                Some(0)
            }
            (
                Self::SubsplitDisplayMode,
                Value::SubsplitDisplayMode(SubsplitDisplayMode::CurrentGroupExpanded),
            ) => Some(1),
            (
                Self::SubsplitDisplayMode,
                Value::SubsplitDisplayMode(SubsplitDisplayMode::AllGroupsExpanded),
            ) => Some(2),
            (Self::ColumnKind, Value::ColumnKind(ColumnKind::Time)) => Some(0),
            (Self::ColumnKind, Value::ColumnKind(ColumnKind::Variable)) => Some(1),
            (Self::ColumnStartWith, Value::ColumnStartWith(ColumnStartWith::Empty)) => Some(0),
            (Self::ColumnStartWith, Value::ColumnStartWith(ColumnStartWith::ComparisonTime)) => {
                Some(1)
            }
            (
                Self::ColumnStartWith,
                Value::ColumnStartWith(ColumnStartWith::ComparisonSegmentTime),
            ) => Some(2),
            (Self::ColumnStartWith, Value::ColumnStartWith(ColumnStartWith::PossibleTimeSave)) => {
                Some(3)
            }
            (Self::ColumnUpdateWith, Value::ColumnUpdateWith(ColumnUpdateWith::DontUpdate)) => {
                Some(0)
            }
            (Self::ColumnUpdateWith, Value::ColumnUpdateWith(ColumnUpdateWith::SplitTime)) => {
                Some(1)
            }
            (Self::ColumnUpdateWith, Value::ColumnUpdateWith(ColumnUpdateWith::Delta)) => Some(2),
            (
                Self::ColumnUpdateWith,
                Value::ColumnUpdateWith(ColumnUpdateWith::DeltaWithFallback),
            ) => Some(3),
            (Self::ColumnUpdateWith, Value::ColumnUpdateWith(ColumnUpdateWith::SegmentTime)) => {
                Some(4)
            }
            (Self::ColumnUpdateWith, Value::ColumnUpdateWith(ColumnUpdateWith::SegmentDelta)) => {
                Some(5)
            }
            (
                Self::ColumnUpdateWith,
                Value::ColumnUpdateWith(ColumnUpdateWith::SegmentDeltaWithFallback),
            ) => Some(6),
            (
                Self::ColumnUpdateTrigger,
                Value::ColumnUpdateTrigger(ColumnUpdateTrigger::OnStartingSegment),
            ) => Some(0),
            (
                Self::ColumnUpdateTrigger,
                Value::ColumnUpdateTrigger(ColumnUpdateTrigger::Contextual),
            ) => Some(1),
            (
                Self::ColumnUpdateTrigger,
                Value::ColumnUpdateTrigger(ColumnUpdateTrigger::OnEndingSegment),
            ) => Some(2),
            _ => None,
        }
    }

    pub(super) const fn value_from_selected(self, selected: usize) -> Option<Value> {
        match (self, selected) {
            (Self::IconDisplayMode, 0) => Some(Value::IconDisplayMode(IconDisplayMode::Hidden)),
            (Self::IconDisplayMode, 1) => Some(Value::IconDisplayMode(IconDisplayMode::BothRows)),
            (Self::IconDisplayMode, 2) => Some(Value::IconDisplayMode(IconDisplayMode::FirstRow)),
            (Self::LayoutDirection, 0) => Some(Value::LayoutDirection(LayoutDirection::Vertical)),
            (Self::LayoutDirection, 1) => Some(Value::LayoutDirection(LayoutDirection::Horizontal)),
            (Self::Alignment, 0) => Some(Value::Alignment(Alignment::Auto)),
            (Self::Alignment, 1) => Some(Value::Alignment(Alignment::Left)),
            (Self::Alignment, 2) => Some(Value::Alignment(Alignment::Center)),
            (Self::Accuracy, 0) => Some(Value::Accuracy(Accuracy::Seconds)),
            (Self::Accuracy, 1) => Some(Value::Accuracy(Accuracy::Tenths)),
            (Self::Accuracy, 2) => Some(Value::Accuracy(Accuracy::Hundredths)),
            (Self::Accuracy, 3) => Some(Value::Accuracy(Accuracy::Milliseconds)),
            (Self::DigitsFormat, 0) => Some(Value::DigitsFormat(DigitsFormat::SingleDigitSeconds)),
            (Self::DigitsFormat, 1) => Some(Value::DigitsFormat(DigitsFormat::DoubleDigitSeconds)),
            (Self::DigitsFormat, 2) => Some(Value::DigitsFormat(DigitsFormat::SingleDigitMinutes)),
            (Self::DigitsFormat, 3) => Some(Value::DigitsFormat(DigitsFormat::DoubleDigitMinutes)),
            (Self::DigitsFormat, 4) => Some(Value::DigitsFormat(DigitsFormat::SingleDigitHours)),
            (Self::DigitsFormat, 5) => Some(Value::DigitsFormat(DigitsFormat::DoubleDigitHours)),
            (Self::OptionalTimingMethod, 0) => Some(Value::OptionalTimingMethod(None)),
            (Self::OptionalTimingMethod, 1) => {
                Some(Value::OptionalTimingMethod(Some(TimingMethod::RealTime)))
            }
            (Self::OptionalTimingMethod, 2) => {
                Some(Value::OptionalTimingMethod(Some(TimingMethod::GameTime)))
            }
            (Self::SubsplitDisplayMode, 0) => {
                Some(Value::SubsplitDisplayMode(SubsplitDisplayMode::Flat))
            }
            (Self::SubsplitDisplayMode, 1) => Some(Value::SubsplitDisplayMode(
                SubsplitDisplayMode::CurrentGroupExpanded,
            )),
            (Self::SubsplitDisplayMode, 2) => Some(Value::SubsplitDisplayMode(
                SubsplitDisplayMode::AllGroupsExpanded,
            )),
            (Self::ColumnKind, 0) => Some(Value::ColumnKind(ColumnKind::Time)),
            (Self::ColumnKind, 1) => Some(Value::ColumnKind(ColumnKind::Variable)),
            (Self::ColumnStartWith, 0) => Some(Value::ColumnStartWith(ColumnStartWith::Empty)),
            (Self::ColumnStartWith, 1) => {
                Some(Value::ColumnStartWith(ColumnStartWith::ComparisonTime))
            }
            (Self::ColumnStartWith, 2) => Some(Value::ColumnStartWith(
                ColumnStartWith::ComparisonSegmentTime,
            )),
            (Self::ColumnStartWith, 3) => {
                Some(Value::ColumnStartWith(ColumnStartWith::PossibleTimeSave))
            }
            (Self::ColumnUpdateWith, 0) => {
                Some(Value::ColumnUpdateWith(ColumnUpdateWith::DontUpdate))
            }
            (Self::ColumnUpdateWith, 1) => {
                Some(Value::ColumnUpdateWith(ColumnUpdateWith::SplitTime))
            }
            (Self::ColumnUpdateWith, 2) => Some(Value::ColumnUpdateWith(ColumnUpdateWith::Delta)),
            (Self::ColumnUpdateWith, 3) => {
                Some(Value::ColumnUpdateWith(ColumnUpdateWith::DeltaWithFallback))
            }
            (Self::ColumnUpdateWith, 4) => {
                Some(Value::ColumnUpdateWith(ColumnUpdateWith::SegmentTime))
            }
            (Self::ColumnUpdateWith, 5) => {
                Some(Value::ColumnUpdateWith(ColumnUpdateWith::SegmentDelta))
            }
            (Self::ColumnUpdateWith, 6) => Some(Value::ColumnUpdateWith(
                ColumnUpdateWith::SegmentDeltaWithFallback,
            )),
            (Self::ColumnUpdateTrigger, 0) => Some(Value::ColumnUpdateTrigger(
                ColumnUpdateTrigger::OnStartingSegment,
            )),
            (Self::ColumnUpdateTrigger, 1) => {
                Some(Value::ColumnUpdateTrigger(ColumnUpdateTrigger::Contextual))
            }
            (Self::ColumnUpdateTrigger, 2) => Some(Value::ColumnUpdateTrigger(
                ColumnUpdateTrigger::OnEndingSegment,
            )),
            _ => None,
        }
    }
}
