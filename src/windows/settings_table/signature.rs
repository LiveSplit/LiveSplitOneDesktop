//! Existing settings-panel structural signatures for rebuild comparison.
//!
//! Signatures record field labels and control kinds, including the two special
//! hint mappings. They deliberately omit current values, tooltips and context
//! lists; embedding windows remain responsible for their other synchronization.
//! This module constructs no widgets and preserves the original signature policy.

use super::{DropdownSettingKind, Field, FieldHint, SettingsDescription, TextSettingKind, Value};

#[derive(Clone, PartialEq, Eq)]
pub(in crate::windows) struct SettingsPanelSignature(Vec<SettingRowSignature>);

pub(in crate::windows) fn settings_panel_signature(
    description: &SettingsDescription,
) -> SettingsPanelSignature {
    SettingsPanelSignature(
        description
            .fields
            .iter()
            .map(|field| SettingRowSignature {
                label: field.text.to_string(),
                content: setting_row_content(field),
            })
            .collect(),
    )
}

#[derive(Clone, PartialEq, Eq)]
struct SettingRowSignature {
    label: String,
    content: SettingRowContent,
}

#[derive(Clone, PartialEq, Eq)]
enum SettingRowContent {
    Bool,
    Text(TextSettingKind),
    Hotkey,
    Comparison,
    CustomVariable,
    OptionalString,
    OptionalUInt,
    Font,
    Gradient,
    ListGradient,
    DeltaGradient,
    LayoutBackground,
    Dropdown(DropdownSettingKind),
    Color,
    OptionalColor,
}

fn setting_row_content(field: &Field) -> SettingRowContent {
    if matches!(field.hint, Some(FieldHint::Comparison))
        && matches!(field.value, Value::OptionalString(_))
    {
        return SettingRowContent::Comparison;
    }

    if matches!(field.hint, Some(FieldHint::CustomVariable))
        && matches!(field.value, Value::String(_))
    {
        return SettingRowContent::CustomVariable;
    }

    match &field.value {
        Value::Bool(_) => SettingRowContent::Bool,
        Value::String(_) => SettingRowContent::Text(TextSettingKind::String),
        Value::UInt(_) => SettingRowContent::Text(TextSettingKind::UInt),
        Value::OptionalUInt(_) => SettingRowContent::OptionalUInt,
        Value::Int(_) => SettingRowContent::Text(TextSettingKind::Int),
        Value::OptionalString(_) => SettingRowContent::OptionalString,
        Value::Hotkey(_) => SettingRowContent::Hotkey,
        Value::Font(_) => SettingRowContent::Font,
        Value::Gradient(_) => SettingRowContent::Gradient,
        Value::ListGradient(_) => SettingRowContent::ListGradient,
        Value::DeltaGradient(_) => SettingRowContent::DeltaGradient,
        Value::LayoutBackground(_) => SettingRowContent::LayoutBackground,
        Value::LayoutDirection(_) => {
            SettingRowContent::Dropdown(DropdownSettingKind::LayoutDirection)
        }
        Value::Alignment(_) => SettingRowContent::Dropdown(DropdownSettingKind::Alignment),
        Value::Accuracy(_) => SettingRowContent::Dropdown(DropdownSettingKind::Accuracy),
        Value::DigitsFormat(_) => SettingRowContent::Dropdown(DropdownSettingKind::DigitsFormat),
        Value::OptionalTimingMethod(_) => {
            SettingRowContent::Dropdown(DropdownSettingKind::OptionalTimingMethod)
        }
        Value::SubsplitDisplayMode(_) => {
            SettingRowContent::Dropdown(DropdownSettingKind::SubsplitDisplayMode)
        }
        Value::IconDisplayMode(_) => {
            SettingRowContent::Dropdown(DropdownSettingKind::IconDisplayMode)
        }
        Value::ColumnKind(_) => SettingRowContent::Dropdown(DropdownSettingKind::ColumnKind),
        Value::ColumnStartWith(_) => {
            SettingRowContent::Dropdown(DropdownSettingKind::ColumnStartWith)
        }
        Value::ColumnUpdateWith(_) => {
            SettingRowContent::Dropdown(DropdownSettingKind::ColumnUpdateWith)
        }
        Value::ColumnUpdateTrigger(_) => {
            SettingRowContent::Dropdown(DropdownSettingKind::ColumnUpdateTrigger)
        }
        Value::Color(_) => SettingRowContent::Color,
        Value::OptionalColor(_) => SettingRowContent::OptionalColor,
    }
}
