//! Basic, optional-text and dynamic-selection setting-row construction.
//!
//! Callers supply labels, language, context and apply messages; returned bindings
//! retain the controls for extraction. This module does not apply settings or own
//! native windows. Existing orphaned comparison/custom-variable options and optional
//! control visibility are preserved so merely opening an editor cannot erase them.

use super::super::text::setting_text_input_handle;
use super::super::{
    Align, AppearanceHandle, DropdownHandle, DropdownSettingKind, DropdownWidget, Flexible,
    HorizontalAlign, Hotkey, HotkeyButtonHandle, HotkeyButtonWidget, HotkeyClearWidget,
    HotkeyDisplayResolver, Label, Lang, Row, SettingBinding, TextBlockAlign, TextBlockStyle,
    TextBlockWidget, TextInputWidget, TextSettingKind, ToggleHandle, ToggleVisibility,
    ToggleWidget, TooltipWidget, Value, VerticalAlign, tr,
};
use super::{SettingRow, SettingRowWidgets, setting_value_cell, value_text_style};

pub(super) fn build_text_row<Message: 'static>(
    row: SettingRow<'_>,
    value: String,
    kind: TextSettingKind,
) -> (SettingRowWidgets<Message>, Option<SettingBinding>) {
    let handle = setting_text_input_handle(value, "", kind, row.appearance);
    (
        row.widgets(setting_value_cell(TextInputWidget::new(
            handle.clone(),
            row.popups,
        ))),
        Some(SettingBinding::Text {
            index: row.index,
            kind,
            handle,
        }),
    )
}

pub(super) fn build_hotkey_row<Message: 'static>(
    row: SettingRow<'_>,
    value: Option<Hotkey>,
    hotkey_display_resolver: Option<HotkeyDisplayResolver>,
    lang: Lang,
    appearance: &AppearanceHandle,
) -> (SettingRowWidgets<Message>, Option<SettingBinding>) {
    let handle = HotkeyButtonHandle::new(value, hotkey_display_resolver);
    let control = Row::new()
        .spacing(10.0)
        .vertical_align(VerticalAlign::Center)
        .push(
            Flexible::new(TooltipWidget::new_with_style(
                HotkeyButtonWidget::new(handle.clone(), appearance.clone()),
                tr(Label::HotkeyButtonTooltip, lang),
                row.appearance.tooltip_style(),
                row.popups,
            ))
            .grow(1.0),
        )
        .push(HotkeyClearWidget::new(handle.clone(), appearance.clone()));
    (
        row.widgets(setting_value_cell(control)),
        Some(SettingBinding::Hotkey {
            index: row.index,
            handle,
        }),
    )
}

pub(super) fn build_optional_string_row<Message: Clone + 'static>(
    row: SettingRow<'_>,
    value: Option<&str>,
    apply_message: Message,
    lang: Lang,
) -> (SettingRowWidgets<Message>, Option<SettingBinding>) {
    let enabled = ToggleHandle::new(value.is_some());
    let handle = setting_text_input_handle(
        value.unwrap_or_default().to_owned(),
        tr(Label::Automatic, lang),
        TextSettingKind::String,
        row.appearance,
    );
    let mut control = Row::new()
        .spacing(10.0)
        .vertical_align(VerticalAlign::Center)
        .push(
            ToggleWidget::<Message>::new_with_style(
                "",
                enabled.clone(),
                row.appearance.toggle_style(),
            )
            .with_message(apply_message),
        );
    control = control.push(ToggleVisibility::new(
        Flexible::new(TextInputWidget::new(handle.clone(), row.popups)).grow(1.0),
        enabled.clone(),
    ));
    (
        row.widgets(setting_value_cell(control)),
        Some(SettingBinding::OptionalString {
            index: row.index,
            enabled,
            handle,
        }),
    )
}

pub(super) fn build_comparison_row<Message: Clone + 'static>(
    row: SettingRow<'_>,
    value: Option<&str>,
    comparisons: &[String],
    lang: Lang,
) -> (SettingRowWidgets<Message>, Option<SettingBinding>) {
    let mut items = vec![tr(Label::CurrentComparison, lang).to_owned()];
    let mut values = vec![None];

    // Layout files can outlive the run they were configured against, so a
    // comparison override may point to a comparison name that no longer exists
    // in the currently loaded run. We keep that orphaned value as an explicit
    // option instead of silently collapsing it back to "Current Comparison",
    // which would hide the mismatch and make a mere visit to the editor lose
    // information.
    if let Some(current) = value
        && !comparisons.iter().any(|comparison| comparison == current)
    {
        items.push(current.to_owned());
        values.push(Some(current.to_owned()));
    }

    for comparison in comparisons {
        items.push(comparison.clone());
        values.push(Some(comparison.clone()));
    }

    let selected_index = match value {
        None => Some(0),
        Some(current) => values
            .iter()
            .position(|candidate| candidate.as_deref() == Some(current)),
    };
    let handle = DropdownHandle::new(items, selected_index);
    (
        row.widgets(setting_value_cell(DropdownWidget::new_with_style(
            handle.clone(),
            tr(Label::SelectOption, lang),
            row.appearance.dropdown_style(),
            row.popups,
        ))),
        Some(SettingBinding::Comparison {
            index: row.index,
            handle,
            values,
        }),
    )
}

pub(super) fn build_custom_variable_row<Message: 'static>(
    row: SettingRow<'_>,
    value: &str,
    custom_variables: &[String],
    lang: Lang,
) -> (SettingRowWidgets<Message>, Option<SettingBinding>) {
    if custom_variables.is_empty() {
        return (
            row.widgets(setting_value_cell(
                Align::new(TooltipWidget::new_with_style(
                    TextBlockWidget::new(
                        tr(Label::CustomVariableNoneAvailable, lang),
                        TextBlockStyle {
                            wrap: true,
                            align: TextBlockAlign::Center,
                            ..value_text_style(row.appearance)
                        },
                    ),
                    tr(Label::CustomVariableNoneAvailableTooltip, lang),
                    row.appearance.tooltip_style(),
                    row.popups,
                ))
                .horizontal(HorizontalAlign::Center),
            )),
            None,
        );
    }

    let mut items = vec![String::new()];
    let mut values = vec![String::new()];

    // Layouts can outlive the run they were configured against, so keep an
    // orphaned custom variable name selectable instead of silently clearing it
    // when the currently loaded run no longer exposes that variable.
    if !value.is_empty() && !custom_variables.iter().any(|candidate| candidate == value) {
        items.push(value.to_owned());
        values.push(value.to_owned());
    }

    for variable in custom_variables {
        items.push(variable.clone());
        values.push(variable.clone());
    }

    let selected_index = values.iter().position(|candidate| candidate == value);
    let handle = DropdownHandle::new(items, selected_index.or(Some(0)));
    (
        row.widgets(setting_value_cell(DropdownWidget::new_with_style(
            handle.clone(),
            tr(Label::SelectOption, lang),
            row.appearance.dropdown_style(),
            row.popups,
        ))),
        Some(SettingBinding::CustomVariable {
            index: row.index,
            handle,
            values,
        }),
    )
}

pub(super) fn build_optional_uint_row<Message: Clone + 'static>(
    row: SettingRow<'_>,
    value: Option<u64>,
    apply_message: Message,
    lang: Lang,
) -> (SettingRowWidgets<Message>, Option<SettingBinding>) {
    let enabled = ToggleHandle::new(value.is_some());
    let handle = setting_text_input_handle(
        value.map(|value| value.to_string()).unwrap_or_default(),
        tr(Label::Automatic, lang),
        TextSettingKind::UInt,
        row.appearance,
    );
    let mut control = Row::new()
        .spacing(10.0)
        .vertical_align(VerticalAlign::Center)
        .push(
            ToggleWidget::<Message>::new_with_style(
                "",
                enabled.clone(),
                row.appearance.toggle_style(),
            )
            .with_message(apply_message),
        );
    control = control.push(ToggleVisibility::new(
        Flexible::new(TextInputWidget::new(handle.clone(), row.popups)).grow(1.0),
        enabled.clone(),
    ));
    (
        row.widgets(setting_value_cell(control)),
        Some(SettingBinding::OptionalUInt {
            index: row.index,
            enabled,
            handle,
        }),
    )
}

pub(super) fn build_dropdown_row<Message: 'static>(
    row: SettingRow<'_>,
    value: &Value,
    kind: DropdownSettingKind,
    lang: Lang,
) -> (SettingRowWidgets<Message>, Option<SettingBinding>) {
    let handle = DropdownHandle::new(kind.labels(lang), kind.selected_index(value));
    (
        row.widgets(setting_value_cell(DropdownWidget::new_with_style(
            handle.clone(),
            tr(Label::SelectOption, lang),
            row.appearance.dropdown_style(),
            row.popups,
        ))),
        Some(SettingBinding::Dropdown {
            index: row.index,
            kind,
            handle,
        }),
    )
}
