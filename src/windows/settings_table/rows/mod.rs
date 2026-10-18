//! Field-to-row dispatch and the shared label/value cell composition.
//!
//! Basic, font and color builders own their control trees; bindings own extraction
//! and embedding windows own apply/rebuild workflows. Keep descriptions, returned
//! rows and binding indices in the same order, with caller-provided messages,
//! language, styles and dynamic context.

mod basic;
mod colors;
mod font;

use super::{
    Align, DropdownHandle, DropdownSelectionVisibility, DropdownSettingKind, DropdownWidget, Field,
    FieldHint, Flexible, HorizontalAlign, HotkeyDisplayResolver, Label, Lang, Row, SettingBinding,
    SettingsUiContext, TextBlockStyle, TextBlockWidget, TextSettingKind, ToggleHandle,
    ToggleWidget, TooltipLabel, TooltipWidget, Value, VerticalAlign, Widget, body_text_style,
    dropdown_style, muted_text_style, toggle_style, tooltip_style, tr,
};
use basic::{
    build_comparison_row, build_custom_variable_row, build_dropdown_row, build_hotkey_row,
    build_optional_string_row, build_optional_uint_row, build_text_row,
};
use colors::{
    build_color_row, build_delta_gradient_row, build_gradient_row, build_layout_background_row,
    build_list_gradient_row,
};
use font::build_font_row;

pub(super) struct SettingRowWidgets<Message> {
    pub(super) label: Box<dyn Widget<Message>>,
    pub(super) value: Box<dyn Widget<Message>>,
}

pub(super) fn build_setting_row<Message: Clone + 'static>(
    index: usize,
    field: &Field,
    apply_message: Message,
    hotkey_display_resolver: Option<HotkeyDisplayResolver>,
    lang: Option<Lang>,
    context: &SettingsUiContext<'_>,
) -> (SettingRowWidgets<Message>, Option<SettingBinding>) {
    let label = field.text.as_ref();
    let tooltip = field.tooltip.as_ref();
    match &field.value {
        Value::Bool(current) => {
            let handle = ToggleHandle::new(*current);
            let value = centered_setting_value_cell(
                ToggleWidget::<Message>::new("", handle.clone())
                    .with_style(toggle_style())
                    .with_message(apply_message),
            );
            (
                setting_row_widgets(label, tooltip, value),
                Some(SettingBinding::Bool { index, handle }),
            )
        }
        Value::String(current) => {
            if matches!(field.hint, Some(FieldHint::CustomVariable)) {
                build_custom_variable_row(
                    label,
                    tooltip,
                    index,
                    current,
                    context.custom_variables,
                    lang,
                )
            } else {
                build_text_row(
                    label,
                    tooltip,
                    index,
                    current.clone(),
                    TextSettingKind::String,
                )
            }
        }
        Value::UInt(current) => build_text_row(
            label,
            tooltip,
            index,
            current.to_string(),
            TextSettingKind::UInt,
        ),
        Value::OptionalUInt(current) => {
            build_optional_uint_row(label, tooltip, index, *current, apply_message, lang)
        }
        Value::Int(current) => build_text_row(
            label,
            tooltip,
            index,
            current.to_string(),
            TextSettingKind::Int,
        ),
        Value::OptionalString(current) => {
            if matches!(field.hint, Some(FieldHint::Comparison)) {
                build_comparison_row(
                    label,
                    tooltip,
                    index,
                    current.as_deref(),
                    context.comparisons,
                    lang,
                )
            } else {
                build_optional_string_row(
                    label,
                    tooltip,
                    index,
                    current.as_deref(),
                    apply_message,
                    lang,
                )
            }
        }
        Value::Hotkey(current) => build_hotkey_row(
            label,
            tooltip,
            index,
            *current,
            hotkey_display_resolver,
            lang,
        ),
        Value::Font(current) => build_font_row(
            label,
            tooltip,
            index,
            current.as_ref(),
            apply_message,
            lang,
            context.fonts,
        ),
        Value::Gradient(current) => build_gradient_row(label, tooltip, index, *current, lang),
        Value::ListGradient(current) => {
            build_list_gradient_row(label, tooltip, index, *current, lang)
        }
        Value::DeltaGradient(current) => {
            build_delta_gradient_row(label, tooltip, index, *current, lang)
        }
        Value::LayoutBackground(current) => {
            build_layout_background_row(label, tooltip, index, *current, lang)
        }
        Value::LayoutDirection(_) => build_dropdown_row(
            label,
            tooltip,
            index,
            &field.value,
            DropdownSettingKind::LayoutDirection,
            lang,
        ),
        Value::Alignment(_) => build_dropdown_row(
            label,
            tooltip,
            index,
            &field.value,
            DropdownSettingKind::Alignment,
            lang,
        ),
        Value::Accuracy(_) => build_dropdown_row(
            label,
            tooltip,
            index,
            &field.value,
            DropdownSettingKind::Accuracy,
            lang,
        ),
        Value::DigitsFormat(_) => build_dropdown_row(
            label,
            tooltip,
            index,
            &field.value,
            DropdownSettingKind::DigitsFormat,
            lang,
        ),
        Value::OptionalTimingMethod(_) => build_dropdown_row(
            label,
            tooltip,
            index,
            &field.value,
            DropdownSettingKind::OptionalTimingMethod,
            lang,
        ),
        Value::SubsplitDisplayMode(_) => build_dropdown_row(
            label,
            tooltip,
            index,
            &field.value,
            DropdownSettingKind::SubsplitDisplayMode,
            lang,
        ),
        Value::IconDisplayMode(_) => build_dropdown_row(
            label,
            tooltip,
            index,
            &field.value,
            DropdownSettingKind::IconDisplayMode,
            lang,
        ),
        Value::ColumnKind(_) => build_dropdown_row(
            label,
            tooltip,
            index,
            &field.value,
            DropdownSettingKind::ColumnKind,
            lang,
        ),
        Value::ColumnStartWith(_) => build_dropdown_row(
            label,
            tooltip,
            index,
            &field.value,
            DropdownSettingKind::ColumnStartWith,
            lang,
        ),
        Value::ColumnUpdateWith(_) => build_dropdown_row(
            label,
            tooltip,
            index,
            &field.value,
            DropdownSettingKind::ColumnUpdateWith,
            lang,
        ),
        Value::ColumnUpdateTrigger(_) => build_dropdown_row(
            label,
            tooltip,
            index,
            &field.value,
            DropdownSettingKind::ColumnUpdateTrigger,
            lang,
        ),
        Value::Color(current) => {
            build_color_row(label, tooltip, index, Some(*current), false, apply_message)
        }
        Value::OptionalColor(current) => {
            build_color_row(label, tooltip, index, *current, true, apply_message)
        }
    }
}

fn dropdown_only_variant<Message: 'static>(
    lang: Option<Lang>,
    kind: DropdownHandle,
    visible_indices: &'static [usize],
) -> DropdownSelectionVisibility<Message> {
    DropdownSelectionVisibility::new(
        Flexible::new(
            DropdownWidget::new(kind.clone(), tr(Label::SelectOption, lang))
                .with_style(dropdown_style()),
        )
        .grow(1.0),
        kind,
        visible_indices,
    )
}

fn dropdown_trailing_variant<Message: 'static>(
    lang: Option<Lang>,
    kind: DropdownHandle,
    visible_indices: &'static [usize],
    trailing: impl Widget<Message> + 'static,
) -> DropdownSelectionVisibility<Message> {
    DropdownSelectionVisibility::new(
        Row::new()
            .spacing(10.0)
            .vertical_align(VerticalAlign::Center)
            .push(
                Flexible::new(
                    DropdownWidget::new(kind.clone(), tr(Label::SelectOption, lang))
                        .with_style(dropdown_style()),
                )
                .grow(1.0),
            )
            .push(trailing),
        kind,
        visible_indices,
    )
}

fn setting_row_widgets<Message: 'static>(
    label: &str,
    tooltip: &str,
    value: impl Widget<Message> + 'static,
) -> SettingRowWidgets<Message> {
    SettingRowWidgets {
        label: Box::new(setting_label_cell(label.to_owned(), tooltip.to_owned())),
        value: Box::new(value),
    }
}

fn setting_label_cell<Message: 'static>(label: String, tooltip: String) -> impl Widget<Message> {
    let label =
        Align::new(TextBlockWidget::new(label, label_text_style())).vertical(VerticalAlign::Center);
    if tooltip.is_empty() {
        TooltipLabel::Plain(label)
    } else {
        TooltipLabel::WithTooltip(TooltipWidget::new(label, tooltip).with_style(tooltip_style()))
    }
}

fn setting_value_cell<Message: 'static>(value: impl Widget<Message> + 'static) -> Align<Message> {
    Align::new(value)
        .horizontal(HorizontalAlign::Stretch)
        .vertical(VerticalAlign::Center)
}

fn centered_setting_value_cell<Message: 'static>(
    value: impl Widget<Message> + 'static,
) -> Align<Message> {
    Align::new(value)
        .horizontal(HorizontalAlign::Center)
        .vertical(VerticalAlign::Center)
}

pub(super) fn empty_setting_value_cell<Message: 'static>() -> Align<Message> {
    setting_value_cell(TextBlockWidget::new("", value_text_style()))
}

fn label_text_style() -> TextBlockStyle {
    body_text_style()
}

pub(super) fn value_text_style() -> TextBlockStyle {
    TextBlockStyle {
        wrap: false,
        ..muted_text_style()
    }
}

fn font_option_row<Message: 'static>(
    label: &str,
    control: impl Widget<Message> + 'static,
) -> Row<Message> {
    Row::new()
        .spacing(8.0)
        .vertical_align(VerticalAlign::Center)
        .push(
            Flexible::new(TextBlockWidget::new(label, value_text_style()))
                .shrink(0.0)
                .min_width(56.0),
        )
        .push(Flexible::new(control).grow(1.0))
}
