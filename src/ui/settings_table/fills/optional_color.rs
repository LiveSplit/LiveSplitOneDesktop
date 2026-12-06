//! Retain an optional color and its last custom draft for the lifetime of the
//! settings row. Only the selected mode contributes a value to the layout.

use crate::{
    localization::Label,
    ui::settings_table::{
        fills::color_conversion::{
            color_value_from_settings_color, settings_color_from_color_value,
        },
        tr,
    },
};
use livesplit_core::{
    Lang,
    settings::{Color as SettingsColor, Value},
};
use livesplit_gui::widgets::{ColorPickerHandle, ColorValue, SegmentedControlHandle};

#[derive(Clone)]
pub struct OptionalColorBinding {
    pub mode: SegmentedControlHandle,
    pub color: ColorPickerHandle,
}

impl OptionalColorBinding {
    pub fn new(value: Option<SettingsColor>, lang: Lang) -> Self {
        Self {
            mode: SegmentedControlHandle::new(
                [tr(Label::NotSpecified, lang), tr(Label::CustomColor, lang)],
                usize::from(value.is_some()),
            ),
            color: ColorPickerHandle::new(color_value_from_settings_color(
                value.unwrap_or_else(SettingsColor::white),
            )),
        }
    }

    pub fn is_custom(&self) -> bool {
        self.mode.selected() == 1
    }

    pub fn selected(&self) -> Option<ColorValue> {
        self.is_custom().then(|| self.color.get())
    }

    pub fn current_value(&self, current: &Value) -> Option<Value> {
        let Value::OptionalColor(current) = current else {
            return None;
        };
        let next = self.selected().map(settings_color_from_color_value);
        (next != *current).then_some(Value::OptionalColor(next))
    }
}
