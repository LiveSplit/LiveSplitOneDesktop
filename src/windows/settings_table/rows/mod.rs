//! Field-to-row dispatch and the shared label/value cell composition.
//!
//! Basic, font and color builders own their control trees; bindings own extraction
//! and embedding windows own apply/rebuild workflows. Keep descriptions, returned
//! rows and binding indices in the same order, with caller-provided messages,
//! language, styles and dynamic context.

mod basic;
mod colors;
mod editor_popup;
mod font;

#[cfg(test)]
mod popup_tests;

use crate::{
    localization::{color_picker_labels, text_input_action_labels},
    windows::{
        EditorControls,
        settings_table::{
            Align, Appearance, ColorPicker, ColorPickerHandle, Dropdown, DropdownHandle,
            DropdownSelectionVisibility, DropdownSettingKind, Field, FieldHint, Flexible,
            HorizontalAlign, HotkeyDisplayResolver, Label, Lang, Row, SettingBinding,
            SettingsPanelAppearance, SettingsPanelMessages, SettingsUiContext, TextBlock,
            TextBlockStyle, TextSettingKind, Toggle, ToggleHandle, Tooltip, TooltipLabel, Value,
            VerticalAlign, Widget, tr,
        },
    },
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
use livesplit_gui::widgets::{TextInput, TextInputChrome, TextInputHandle};
use std::rc::Rc;

pub struct SettingRowWidgets<Message> {
    pub label: Box<dyn Widget<Message>>,
    pub value: Box<dyn Widget<Message>>,
}

/// Borrowed identity and presentation shared by one row's control builders.
/// The snapshot belongs to this assembly, not to later painting or popup opening;
/// live button readers, fonts and dynamic run options remain separate inputs.
#[derive(Clone, Copy)]
struct SettingRow<'a> {
    controls: &'a EditorControls,
    index: usize,
    label: &'a str,
    tooltip: &'a str,
    appearance: Appearance,
    lang: Lang,
}

pub fn build_setting_row<Message: Clone + 'static>(
    index: usize,
    field: &Field,
    messages: &SettingsPanelMessages<Message>,
    hotkey_display_resolver: Option<HotkeyDisplayResolver>,
    lang: Lang,
    context: &SettingsUiContext<'_>,
    appearance: &SettingsPanelAppearance<'_>,
) -> (SettingRowWidgets<Message>, Option<SettingBinding>) {
    let apply_message = messages.apply.clone();

    let row = SettingRow {
        controls: context.controls,
        index,
        lang,
        label: field.text.as_ref(),
        tooltip: field.tooltip.as_ref(),
        appearance: appearance.captured,
    };

    match &field.value {
        Value::Bool(current) => {
            let handle = ToggleHandle::new(*current);

            let value = centered_setting_value_cell(
                Toggle::<Message>::new_with_style(
                    "",
                    handle.clone(),
                    row.appearance.toggle_style(),
                )
                .with_message(apply_message),
            );

            (
                row.widgets(value),
                Some(SettingBinding::Bool { index, handle }),
            )
        }
        Value::String(current) => {
            if matches!(field.hint, Some(FieldHint::CustomVariable)) {
                build_custom_variable_row(row, current, context.custom_variables, lang)
            } else {
                build_text_row(row, current.clone(), TextSettingKind::String)
            }
        }
        Value::UInt(current) => build_text_row(row, current.to_string(), TextSettingKind::UInt),
        Value::OptionalUInt(current) => build_optional_uint_row(row, *current, apply_message, lang),
        Value::Int(current) => build_text_row(row, current.to_string(), TextSettingKind::Int),
        Value::OptionalString(current) => {
            if matches!(field.hint, Some(FieldHint::Comparison)) {
                build_comparison_row(row, current.as_deref(), context.comparisons, lang)
            } else {
                build_optional_string_row(row, current.as_deref(), apply_message, lang)
            }
        }
        Value::Hotkey(current) => build_hotkey_row(
            row,
            *current,
            hotkey_display_resolver,
            lang,
            appearance.live,
        ),
        Value::Font(current) => build_font_row(
            row,
            current.as_ref(),
            apply_message,
            lang,
            context.fonts,
            appearance.live,
        ),
        Value::Gradient(current) => build_gradient_row(row, *current, lang),
        Value::ListGradient(current) => build_list_gradient_row(row, *current, lang),
        Value::DeltaGradient(current) => build_delta_gradient_row(row, *current, lang),
        Value::LayoutBackground(current) => {
            build_layout_background_row(row, *current, lang, appearance.live, messages.clone())
        }
        Value::LayoutDirection(_) => build_dropdown_row(
            row,
            &field.value,
            DropdownSettingKind::LayoutDirection,
            lang,
        ),
        Value::Alignment(_) => {
            build_dropdown_row(row, &field.value, DropdownSettingKind::Alignment, lang)
        }
        Value::Accuracy(_) => {
            build_dropdown_row(row, &field.value, DropdownSettingKind::Accuracy, lang)
        }
        Value::DigitsFormat(_) => {
            build_dropdown_row(row, &field.value, DropdownSettingKind::DigitsFormat, lang)
        }
        Value::OptionalTimingMethod(_) => build_dropdown_row(
            row,
            &field.value,
            DropdownSettingKind::OptionalTimingMethod,
            lang,
        ),
        Value::SubsplitDisplayMode(_) => build_dropdown_row(
            row,
            &field.value,
            DropdownSettingKind::SubsplitDisplayMode,
            lang,
        ),
        Value::IconDisplayMode(_) => build_dropdown_row(
            row,
            &field.value,
            DropdownSettingKind::IconDisplayMode,
            lang,
        ),
        Value::ColumnKind(_) => {
            build_dropdown_row(row, &field.value, DropdownSettingKind::ColumnKind, lang)
        }
        Value::ColumnStartWith(_) => build_dropdown_row(
            row,
            &field.value,
            DropdownSettingKind::ColumnStartWith,
            lang,
        ),
        Value::ColumnUpdateWith(_) => build_dropdown_row(
            row,
            &field.value,
            DropdownSettingKind::ColumnUpdateWith,
            lang,
        ),
        Value::ColumnUpdateTrigger(_) => build_dropdown_row(
            row,
            &field.value,
            DropdownSettingKind::ColumnUpdateTrigger,
            lang,
        ),
        Value::Color(current) => build_color_row(row, Some(*current), false, apply_message),
        Value::OptionalColor(current) => build_color_row(row, *current, true, apply_message),
    }
}

fn dropdown_only_variant<Message: 'static>(
    row: SettingRow<'_>,
    lang: Lang,
    kind: DropdownHandle,
    visible_indices: &'static [usize],
) -> DropdownSelectionVisibility<Message> {
    DropdownSelectionVisibility::new(
        Flexible::new(Dropdown::new_with_style(
            kind.clone(),
            tr(Label::SelectOption, lang),
            row.appearance.dropdown_style(),
            &row.controls.popups,
        ))
        .grow(1.0),
        kind,
        visible_indices,
    )
}

fn dropdown_trailing_variant<Message: 'static>(
    row: SettingRow<'_>,
    lang: Lang,
    kind: DropdownHandle,
    visible_indices: &'static [usize],
    trailing: impl Widget<Message> + 'static,
) -> DropdownSelectionVisibility<Message> {
    DropdownSelectionVisibility::new(
        Row::new()
            .spacing(10.0)
            .vertical_align(VerticalAlign::Center)
            .push(
                Flexible::new(Dropdown::new_with_style(
                    kind.clone(),
                    tr(Label::SelectOption, lang),
                    row.appearance.dropdown_style(),
                    &row.controls.popups,
                ))
                .grow(1.0),
            )
            .push(trailing),
        kind,
        visible_indices,
    )
}

impl SettingRow<'_> {
    fn text_input<T: TextInputChrome>(self, handle: TextInputHandle<T>) -> TextInput<T> {
        self.controls.input(handle).with_action_tooltips(
            text_input_action_labels(self.lang),
            self.appearance.tooltip_style(),
        )
    }

    fn color_picker(self, handle: ColorPickerHandle, label: &str) -> ColorPicker {
        // Color controls retain their request style through popup opening; the
        // runtime supplies separate live paint inputs to the popup's own content.
        ColorPicker::new_with_style(
            handle,
            label,
            Rc::new(color_picker_labels(self.lang)),
            self.appearance.color_picker_style(),
            &self.controls.popups,
        )
        .with_text_clipboard(self.controls.clipboard.clone())
    }

    fn widgets<Message: 'static>(
        self,
        value: impl Widget<Message> + 'static,
    ) -> SettingRowWidgets<Message> {
        SettingRowWidgets {
            label: Box::new(setting_label_cell(
                self.label.to_owned(),
                self.tooltip.to_owned(),
                self.appearance,
                &self.controls.popups,
            )),
            value: Box::new(value),
        }
    }
}

fn setting_label_cell<Message: 'static>(
    label: String,
    tooltip: String,
    appearance: Appearance,
    popups: &livesplit_gui::PopupCommandProducer,
) -> TooltipLabel<Message> {
    let label = Align::new(TextBlock::new(label, appearance.body_text_style()))
        .vertical(VerticalAlign::Center);

    if tooltip.is_empty() {
        TooltipLabel::Plain(label)
    } else {
        TooltipLabel::WithTooltip(Tooltip::new_with_style(
            label,
            tooltip,
            appearance.tooltip_style(),
            popups,
        ))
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

pub fn empty_setting_value_cell<Message: 'static>(appearance: Appearance) -> Align<Message> {
    setting_value_cell(TextBlock::new("", value_text_style(appearance)))
}

pub fn value_text_style(appearance: Appearance) -> TextBlockStyle {
    TextBlockStyle {
        wrap: false,
        ..appearance.muted_text_style()
    }
}

fn option_row<Message: 'static>(
    appearance: Appearance,
    label: &str,
    control: impl Widget<Message> + 'static,
) -> Row<Message> {
    Row::new()
        .spacing(8.0)
        .vertical_align(VerticalAlign::Center)
        .push(
            Flexible::new(TextBlock::new(label, value_text_style(appearance)))
                .shrink(0.0)
                .min_width(56.0),
        )
        .push(Flexible::new(control).grow(1.0))
}
