//! Basic, optional-text and dynamic-selection setting-row construction.
//!
//! Callers supply labels, language, context and apply messages; returned bindings
//! retain the controls for extraction. This module does not apply settings or own
//! native windows. Existing orphaned comparison/custom-variable options and optional
//! control visibility are preserved so merely opening an editor cannot erase them.

use super::super::text::setting_text_input_handle;
use super::super::{
    Align, DropdownHandle, DropdownSettingKind, DropdownWidget, Flexible, HorizontalAlign, Hotkey,
    HotkeyButtonHandle, HotkeyButtonWidget, HotkeyClearWidget, HotkeyDisplayResolver, Label, Lang,
    Row, SettingBinding, TextBlockAlign, TextBlockStyle, TextBlockWidget, TextInputWidget,
    TextSettingKind, ToggleHandle, ToggleVisibility, ToggleWidget, TooltipWidget, Value,
    VerticalAlign, dropdown_style, toggle_style, tooltip_style, tr,
};
use super::{SettingRowWidgets, setting_row_widgets, setting_value_cell, value_text_style};

pub(super) fn build_text_row<Message: 'static>(
    label: &str,
    tooltip: &str,
    index: usize,
    value: String,
    kind: TextSettingKind,
) -> (SettingRowWidgets<Message>, Option<SettingBinding>) {
    let handle = setting_text_input_handle(value, "", kind);
    (
        setting_row_widgets(
            label,
            tooltip,
            setting_value_cell(TextInputWidget::new(handle.clone())),
        ),
        Some(SettingBinding::Text {
            index,
            kind,
            handle,
        }),
    )
}

pub(super) fn build_hotkey_row<Message: 'static>(
    label: &str,
    tooltip: &str,
    index: usize,
    value: Option<Hotkey>,
    hotkey_display_resolver: Option<HotkeyDisplayResolver>,
    lang: Option<Lang>,
) -> (SettingRowWidgets<Message>, Option<SettingBinding>) {
    let handle = HotkeyButtonHandle::new(value, hotkey_display_resolver);
    let control = Row::new()
        .spacing(10.0)
        .vertical_align(VerticalAlign::Center)
        .push(
            Flexible::new(
                TooltipWidget::new(
                    HotkeyButtonWidget::new(handle.clone()),
                    tr(Label::HotkeyButtonTooltip, lang),
                )
                .with_style(tooltip_style()),
            )
            .grow(1.0),
        )
        .push(HotkeyClearWidget::new(handle.clone()));
    (
        setting_row_widgets(label, tooltip, setting_value_cell(control)),
        Some(SettingBinding::Hotkey { index, handle }),
    )
}

pub(super) fn build_optional_string_row<Message: Clone + 'static>(
    label: &str,
    tooltip: &str,
    index: usize,
    value: Option<&str>,
    apply_message: Message,
    lang: Option<Lang>,
) -> (SettingRowWidgets<Message>, Option<SettingBinding>) {
    let enabled = ToggleHandle::new(value.is_some());
    let handle = setting_text_input_handle(
        value.unwrap_or_default().to_owned(),
        tr(Label::Automatic, lang),
        TextSettingKind::String,
    );
    let mut control = Row::new()
        .spacing(10.0)
        .vertical_align(VerticalAlign::Center)
        .push(
            ToggleWidget::<Message>::new("", enabled.clone())
                .with_style(toggle_style())
                .with_message(apply_message),
        );
    control = control.push(ToggleVisibility::new(
        Flexible::new(TextInputWidget::new(handle.clone())).grow(1.0),
        enabled.clone(),
    ));
    (
        setting_row_widgets(label, tooltip, setting_value_cell(control)),
        Some(SettingBinding::OptionalString {
            index,
            enabled,
            handle,
        }),
    )
}

pub(super) fn build_comparison_row<Message: Clone + 'static>(
    label: &str,
    tooltip: &str,
    index: usize,
    value: Option<&str>,
    comparisons: &[String],
    lang: Option<Lang>,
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
        setting_row_widgets(
            label,
            tooltip,
            setting_value_cell(
                DropdownWidget::new(handle.clone(), tr(Label::SelectOption, lang))
                    .with_style(dropdown_style()),
            ),
        ),
        Some(SettingBinding::Comparison {
            index,
            handle,
            values,
        }),
    )
}

pub(super) fn build_custom_variable_row<Message: 'static>(
    label: &str,
    tooltip: &str,
    index: usize,
    value: &str,
    custom_variables: &[String],
    lang: Option<Lang>,
) -> (SettingRowWidgets<Message>, Option<SettingBinding>) {
    if custom_variables.is_empty() {
        return (
            setting_row_widgets(
                label,
                tooltip,
                setting_value_cell(
                    Align::new(
                        TooltipWidget::new(
                            TextBlockWidget::new(
                                tr(Label::CustomVariableNoneAvailable, lang),
                                TextBlockStyle {
                                    wrap: true,
                                    align: TextBlockAlign::Center,
                                    ..value_text_style()
                                },
                            ),
                            tr(Label::CustomVariableNoneAvailableTooltip, lang),
                        )
                        .with_style(tooltip_style()),
                    )
                    .horizontal(HorizontalAlign::Center),
                ),
            ),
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
        setting_row_widgets(
            label,
            tooltip,
            setting_value_cell(
                DropdownWidget::new(handle.clone(), tr(Label::SelectOption, lang))
                    .with_style(dropdown_style()),
            ),
        ),
        Some(SettingBinding::CustomVariable {
            index,
            handle,
            values,
        }),
    )
}

pub(super) fn build_optional_uint_row<Message: Clone + 'static>(
    label: &str,
    tooltip: &str,
    index: usize,
    value: Option<u64>,
    apply_message: Message,
    lang: Option<Lang>,
) -> (SettingRowWidgets<Message>, Option<SettingBinding>) {
    let enabled = ToggleHandle::new(value.is_some());
    let handle = setting_text_input_handle(
        value.map(|value| value.to_string()).unwrap_or_default(),
        tr(Label::Automatic, lang),
        TextSettingKind::UInt,
    );
    let mut control = Row::new()
        .spacing(10.0)
        .vertical_align(VerticalAlign::Center)
        .push(
            ToggleWidget::<Message>::new("", enabled.clone())
                .with_style(toggle_style())
                .with_message(apply_message),
        );
    control = control.push(ToggleVisibility::new(
        Flexible::new(TextInputWidget::new(handle.clone())).grow(1.0),
        enabled.clone(),
    ));
    (
        setting_row_widgets(label, tooltip, setting_value_cell(control)),
        Some(SettingBinding::OptionalUInt {
            index,
            enabled,
            handle,
        }),
    )
}

pub(super) fn build_dropdown_row<Message: 'static>(
    label: &str,
    tooltip: &str,
    index: usize,
    value: &Value,
    kind: DropdownSettingKind,
    lang: Option<Lang>,
) -> (SettingRowWidgets<Message>, Option<SettingBinding>) {
    let handle = DropdownHandle::new(kind.labels(lang), kind.selected_index(value));
    (
        setting_row_widgets(
            label,
            tooltip,
            setting_value_cell(
                DropdownWidget::new(handle.clone(), tr(Label::SelectOption, lang))
                    .with_style(dropdown_style()),
            ),
        ),
        Some(SettingBinding::Dropdown {
            index,
            kind,
            handle,
        }),
    )
}
