//! Conversion between the layout's floating-point colors and the GUI picker.
//! Keep channels unquantized until painting so opening an editor is lossless.

use crate::ui::windows::settings_table::{ColorValue, SettingsColor};

pub fn settings_color_from_color_value(color: ColorValue) -> SettingsColor {
    SettingsColor::rgba(color.r, color.g, color.b, color.a)
}

pub fn color_value_from_settings_color(color: SettingsColor) -> ColorValue {
    ColorValue::new(color.red, color.green, color.blue, color.alpha)
}
