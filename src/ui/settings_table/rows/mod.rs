//! Field-to-row dispatch and the shared label/value cell composition.
//!
//! Basic, font and color builders own their control trees; bindings own extraction
//! and embedding windows own apply/rebuild workflows. A row builds one field's
//! widgets and control from caller-provided messages, language, styles and
//! dynamic context; the panel, not the row, knows the field's position.

mod basic;
mod colors;
mod editor_popup;
mod fill_editor;
mod font;
mod image_preview;
mod optional_color;
mod pages;

#[cfg(test)]
mod popup_tests;

use crate::{
    localization::{color_picker_labels, text_input_action_labels},
    ui::{
        editor_controls::EditorControls,
        settings_table::{
            Align, Appearance, ColorPicker, ColorPickerHandle, DropdownSettingKind, Field,
            FieldHint, HorizontalAlign, HotkeyDisplayResolver, Lang, SettingControl,
            SettingsPanelAppearance, SettingsPanelMessages, SettingsUiContext, TextBlock,
            TextSettingKind, Toggle, ToggleHandle, Tooltip, TooltipLabel, Value, VerticalAlign,
            Widget, fills::gradient::GradientBinding,
        },
    },
};
use basic::{
    build_comparison_row, build_custom_variable_row, build_dropdown_row, build_hotkey_row,
    build_optional_string_row, build_optional_uint_row, build_text_row,
};
use colors::{build_color_row, build_gradient_row, build_layout_background_row};
use font::build_font_row;
use livesplit_gui::widgets::{TextInput, TextInputChrome, TextInputHandle};
use std::rc::Rc;

pub struct SettingRowWidgets<Message> {
    pub label: Box<dyn Widget<Message>>,
    pub value: Box<dyn Widget<Message>>,
}

/// Borrowed text and presentation shared by one row's control builders.
/// A row does not know its setting's position in the description; the panel
/// pairs the returned control with it.
/// The snapshot belongs to this assembly, not to later painting or popup opening;
/// live button readers, fonts and dynamic run options remain separate inputs.
#[derive(Clone, Copy)]
struct SettingRow<'a> {
    controls: &'a EditorControls,
    label: &'a str,
    tooltip: &'a str,
    appearance: Appearance,
    lang: Lang,
}

pub fn build_setting_row<Message: Clone + 'static>(
    field: &Field,
    messages: &SettingsPanelMessages<Message>,
    hotkey_display_resolver: Option<HotkeyDisplayResolver>,
    lang: Lang,
    context: &SettingsUiContext<'_>,
    appearance: &SettingsPanelAppearance<'_>,
) -> (SettingRowWidgets<Message>, Option<SettingControl>) {
    let apply_message = messages.apply.clone();

    let row = SettingRow {
        controls: context.controls,
        lang,
        label: field.text.as_ref(),
        tooltip: field.tooltip.as_ref(),
        appearance: appearance.captured,
    };

    match &field.value {
        Value::Bool(current) => {
            let handle = ToggleHandle::new(*current);

            let value = Toggle::new_with_style("", handle.clone(), row.appearance.toggle_style())
                .with_accessibility_label(row.label)
                .with_message(apply_message);

            (row.widgets(value), Some(SettingControl::Bool { handle }))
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
        Value::Gradient(current) => build_gradient_row(
            row,
            GradientBinding::gradient(*current),
            appearance.live,
            apply_message,
        ),
        Value::ListGradient(current) => build_gradient_row(
            row,
            GradientBinding::list(*current),
            appearance.live,
            apply_message,
        ),
        Value::DeltaGradient(current) => build_gradient_row(
            row,
            GradientBinding::delta(*current),
            appearance.live,
            apply_message,
        ),
        Value::LayoutBackground(current) => build_layout_background_row(
            row,
            *current,
            appearance.live,
            context.images,
            messages.clone(),
        ),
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
        Value::Color(current) => build_color_row(row, *current),
        Value::OptionalColor(current) => {
            optional_color::row(row, *current, appearance.live, apply_message)
        }
    }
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
    let label = Align::new(TextBlock::label(label, appearance.body_text_style()))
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
