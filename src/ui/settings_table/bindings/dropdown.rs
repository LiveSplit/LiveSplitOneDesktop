//! The choices of dropdown settings: their order, values and labels.
//!
//! Each kind of dropdown setting has one table of choices. A choice's position
//! in its table is its position in the dropdown, so labels, the selection for a
//! value and the value for a selection all come from that one table and cannot
//! drift apart. Rows build the controls and bindings read their selections;
//! this module owns neither widget state nor apply workflows. Callers supply the
//! language; values of another kind, and positions past the end, have no match.

use crate::{localization::Label, ui::settings_table::tr};
use livesplit_core::{
    Lang, TimingMethod,
    component::{
        detailed_timer::IconDisplayMode,
        splits::{ColumnStartWith, ColumnUpdateTrigger, ColumnUpdateWith, SubsplitDisplayMode},
    },
    layout::LayoutDirection,
    settings::{Alignment, ColumnKind, Value},
    timing::formatter::{Accuracy, DigitsFormat},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DropdownSettingKind {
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

/// One entry of a dropdown: the value it stores and the text it shows.
struct Choice {
    value: Value,
    text: ChoiceText,
}

enum ChoiceText {
    /// Application text, shown in the panel's language.
    Localized(Label),
    /// A sample of a time format, which reads the same in every language.
    Sample(&'static str),
}

const fn localized(value: Value, label: Label) -> Choice {
    Choice {
        value,
        text: ChoiceText::Localized(label),
    }
}

const fn sample(value: Value, text: &'static str) -> Choice {
    Choice {
        value,
        text: ChoiceText::Sample(text),
    }
}

impl DropdownSettingKind {
    pub fn labels(self, lang: Lang) -> Vec<&'static str> {
        self.choices()
            .iter()
            .map(|choice| match choice.text {
                ChoiceText::Localized(label) => tr(label, lang),
                ChoiceText::Sample(text) => text,
            })
            .collect()
    }

    /// The position of `value` in this dropdown, if it is one of its choices.
    pub fn selected_index(self, value: &Value) -> Option<usize> {
        self.choices()
            .iter()
            .position(|choice| choice.value == *value)
    }

    /// The value of the choice at `selected`, if there is one.
    pub fn value_from_selected(self, selected: usize) -> Option<Value> {
        Some(self.choices().get(selected)?.value.clone())
    }

    fn choices(self) -> &'static [Choice] {
        match self {
            Self::IconDisplayMode => &ICON_DISPLAY_MODES,
            Self::SubsplitDisplayMode => &SUBSPLIT_DISPLAY_MODES,
            Self::LayoutDirection => &LAYOUT_DIRECTIONS,
            Self::Alignment => &ALIGNMENTS,
            Self::Accuracy => &ACCURACIES,
            Self::DigitsFormat => &DIGITS_FORMATS,
            Self::OptionalTimingMethod => &OPTIONAL_TIMING_METHODS,
            Self::ColumnKind => &COLUMN_KINDS,
            Self::ColumnStartWith => &COLUMN_STARTS,
            Self::ColumnUpdateWith => &COLUMN_UPDATES,
            Self::ColumnUpdateTrigger => &COLUMN_UPDATE_TRIGGERS,
        }
    }
}

static ICON_DISPLAY_MODES: [Choice; 3] = [
    localized(
        Value::IconDisplayMode(IconDisplayMode::Hidden),
        Label::IconDisplayModeHidden,
    ),
    localized(
        Value::IconDisplayMode(IconDisplayMode::BothRows),
        Label::IconDisplayModeBothRows,
    ),
    localized(
        Value::IconDisplayMode(IconDisplayMode::FirstRow),
        Label::IconDisplayModeFirstRow,
    ),
];

static SUBSPLIT_DISPLAY_MODES: [Choice; 3] = [
    localized(
        Value::SubsplitDisplayMode(SubsplitDisplayMode::Flat),
        Label::SubsplitDisplayModeFlat,
    ),
    localized(
        Value::SubsplitDisplayMode(SubsplitDisplayMode::CurrentGroupExpanded),
        Label::SubsplitDisplayModeCurrentGroupExpanded,
    ),
    localized(
        Value::SubsplitDisplayMode(SubsplitDisplayMode::AllGroupsExpanded),
        Label::SubsplitDisplayModeAllGroupsExpanded,
    ),
];

static LAYOUT_DIRECTIONS: [Choice; 2] = [
    localized(
        Value::LayoutDirection(LayoutDirection::Vertical),
        Label::Vertical,
    ),
    localized(
        Value::LayoutDirection(LayoutDirection::Horizontal),
        Label::Horizontal,
    ),
];

static ALIGNMENTS: [Choice; 3] = [
    localized(Value::Alignment(Alignment::Auto), Label::Auto),
    localized(Value::Alignment(Alignment::Left), Label::Left),
    localized(Value::Alignment(Alignment::Center), Label::Center),
];

static ACCURACIES: [Choice; 4] = [
    localized(Value::Accuracy(Accuracy::Seconds), Label::Seconds),
    localized(Value::Accuracy(Accuracy::Tenths), Label::Tenths),
    localized(Value::Accuracy(Accuracy::Hundredths), Label::Hundredths),
    localized(Value::Accuracy(Accuracy::Milliseconds), Label::Milliseconds),
];

static DIGITS_FORMATS: [Choice; 6] = [
    sample(Value::DigitsFormat(DigitsFormat::SingleDigitSeconds), "1"),
    sample(Value::DigitsFormat(DigitsFormat::DoubleDigitSeconds), "01"),
    sample(
        Value::DigitsFormat(DigitsFormat::SingleDigitMinutes),
        "0:01",
    ),
    sample(
        Value::DigitsFormat(DigitsFormat::DoubleDigitMinutes),
        "00:01",
    ),
    sample(
        Value::DigitsFormat(DigitsFormat::SingleDigitHours),
        "0:00:01",
    ),
    sample(
        Value::DigitsFormat(DigitsFormat::DoubleDigitHours),
        "00:00:01",
    ),
];

static OPTIONAL_TIMING_METHODS: [Choice; 3] = [
    localized(Value::OptionalTimingMethod(None), Label::Automatic),
    localized(
        Value::OptionalTimingMethod(Some(TimingMethod::RealTime)),
        Label::RealTime,
    ),
    localized(
        Value::OptionalTimingMethod(Some(TimingMethod::GameTime)),
        Label::GameTime,
    ),
];

static COLUMN_KINDS: [Choice; 2] = [
    localized(Value::ColumnKind(ColumnKind::Time), Label::Time),
    localized(Value::ColumnKind(ColumnKind::Variable), Label::Variable),
];

static COLUMN_STARTS: [Choice; 4] = [
    localized(Value::ColumnStartWith(ColumnStartWith::Empty), Label::Empty),
    localized(
        Value::ColumnStartWith(ColumnStartWith::ComparisonTime),
        Label::ComparisonTime,
    ),
    localized(
        Value::ColumnStartWith(ColumnStartWith::ComparisonSegmentTime),
        Label::ComparisonSegmentTime,
    ),
    localized(
        Value::ColumnStartWith(ColumnStartWith::PossibleTimeSave),
        Label::PossibleTimeSave,
    ),
];

static COLUMN_UPDATES: [Choice; 7] = [
    localized(
        Value::ColumnUpdateWith(ColumnUpdateWith::DontUpdate),
        Label::DontUpdate,
    ),
    localized(
        Value::ColumnUpdateWith(ColumnUpdateWith::SplitTime),
        Label::SplitTime,
    ),
    localized(
        Value::ColumnUpdateWith(ColumnUpdateWith::Delta),
        Label::Delta,
    ),
    localized(
        Value::ColumnUpdateWith(ColumnUpdateWith::DeltaWithFallback),
        Label::DeltaOrSplitTime,
    ),
    localized(
        Value::ColumnUpdateWith(ColumnUpdateWith::SegmentTime),
        Label::SegmentTime,
    ),
    localized(
        Value::ColumnUpdateWith(ColumnUpdateWith::SegmentDelta),
        Label::SegmentDelta,
    ),
    localized(
        Value::ColumnUpdateWith(ColumnUpdateWith::SegmentDeltaWithFallback),
        Label::SegmentDeltaOrSegmentTime,
    ),
];

static COLUMN_UPDATE_TRIGGERS: [Choice; 3] = [
    localized(
        Value::ColumnUpdateTrigger(ColumnUpdateTrigger::OnStartingSegment),
        Label::OnStartingSegment,
    ),
    localized(
        Value::ColumnUpdateTrigger(ColumnUpdateTrigger::Contextual),
        Label::Contextual,
    ),
    localized(
        Value::ColumnUpdateTrigger(ColumnUpdateTrigger::OnEndingSegment),
        Label::OnEndingSegment,
    ),
];

#[cfg(test)]
mod tests {
    //! Table consistency and labels, checked against the localization directly
    //! where a table could pair a value with the wrong text.

    use super::*;

    const KINDS: [DropdownSettingKind; 11] = [
        DropdownSettingKind::IconDisplayMode,
        DropdownSettingKind::SubsplitDisplayMode,
        DropdownSettingKind::LayoutDirection,
        DropdownSettingKind::Alignment,
        DropdownSettingKind::Accuracy,
        DropdownSettingKind::DigitsFormat,
        DropdownSettingKind::OptionalTimingMethod,
        DropdownSettingKind::ColumnKind,
        DropdownSettingKind::ColumnStartWith,
        DropdownSettingKind::ColumnUpdateWith,
        DropdownSettingKind::ColumnUpdateTrigger,
    ];

    #[test]
    fn every_choice_selects_itself_and_has_a_label() {
        for kind in KINDS {
            let count = kind.choices().len();
            assert!(count > 1, "a dropdown offers a choice");
            let labels = kind.labels(Lang::German);
            assert_eq!(labels.len(), count);
            assert!(labels.iter().all(|label| !label.is_empty()));

            for index in 0..count {
                let value = kind.value_from_selected(index).expect("in range");
                assert_eq!(kind.selected_index(&value), Some(index));
            }

            assert!(kind.value_from_selected(count).is_none());
        }
    }

    #[test]
    fn values_of_another_kind_select_nothing() {
        for kind in KINDS {
            for other in KINDS.into_iter().filter(|&other| other != kind) {
                let value = other.value_from_selected(0).expect("in range");
                assert_eq!(kind.selected_index(&value), None);
            }
        }

        assert_eq!(
            DropdownSettingKind::Accuracy.selected_index(&Value::Bool(true)),
            None
        );
    }

    #[test]
    fn labels_follow_the_choice_order_and_language() {
        assert_eq!(
            DropdownSettingKind::Accuracy.labels(Lang::English),
            [
                tr(Label::Seconds, Lang::English),
                tr(Label::Tenths, Lang::English),
                tr(Label::Hundredths, Lang::English),
                tr(Label::Milliseconds, Lang::English),
            ]
        );
        assert_eq!(
            DropdownSettingKind::OptionalTimingMethod.labels(Lang::Japanese)[0],
            tr(Label::Automatic, Lang::Japanese)
        );

        // A choice past the first pairs its own value and text.
        let kind = DropdownSettingKind::ColumnUpdateWith;
        let index = kind
            .selected_index(&Value::ColumnUpdateWith(
                ColumnUpdateWith::DeltaWithFallback,
            ))
            .expect("every update choice is listed");
        assert_eq!(
            kind.labels(Lang::English)[index],
            tr(Label::DeltaOrSplitTime, Lang::English)
        );
        assert_eq!(
            DropdownSettingKind::DigitsFormat.labels(Lang::German),
            ["1", "01", "0:01", "00:01", "0:00:01", "00:00:01"]
        );
    }
}
