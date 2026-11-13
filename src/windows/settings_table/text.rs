//! Text-setting chrome, numeric parsing/spinning and existing input styling.
//!
//! Rows supply text, placeholder, kind and captured appearance; bindings query
//! changes/validation. Chrome never samples preferences during painting.
//! This module does not apply settings or create native windows. Handles remain
//! on the UI thread, and integer parsing and spinning respect the
//! setting's bounds and committed text.

use crate::windows::settings_table::{
    Appearance, FONT_SIZE_CONTROL, FONT_SIZE_HIDDEN, TextInputChrome, TextInputHandle,
    TextInputSpinButtons, TextInputSpinDirection, TextInputStyle, Value,
};
use livesplit_gui::text_input::{NumberSpacing, TextInput, TextInputSingleLineAlign};

#[derive(Clone)]
pub struct SettingTextChrome {
    placeholder: String,
    style: TextInputStyle,
    kind: TextSettingKind,
}

impl TextInputChrome for SettingTextChrome {
    fn label(&self) -> &str {
        ""
    }

    fn placeholder(&self) -> &str {
        &self.placeholder
    }

    fn style(&self, _input: &TextInput) -> TextInputStyle {
        self.style.clone()
    }

    fn spin_buttons(&self, input: &TextInput) -> Option<TextInputSpinButtons> {
        match self.kind {
            TextSettingKind::String => None,
            TextSettingKind::UInt => {
                let decrement_enabled = input
                    .text()
                    .trim()
                    .parse::<u64>()
                    .ok()
                    .is_some_and(|value| value > 0);
                Some(TextInputSpinButtons {
                    increment_enabled: true,
                    decrement_enabled,
                })
            }
            TextSettingKind::Int => Some(TextInputSpinButtons {
                increment_enabled: true,
                decrement_enabled: true,
            }),
        }
    }

    fn apply_spin(&self, input: &mut TextInput, direction: TextInputSpinDirection) -> bool {
        let next_text = match (self.kind, direction) {
            (TextSettingKind::String, _) => return false,
            (TextSettingKind::UInt, TextInputSpinDirection::Increment) => input
                .text()
                .trim()
                .parse::<u64>()
                .ok()
                .and_then(|value| value.checked_add(1))
                .map(|value| value.to_string()),
            (TextSettingKind::UInt, TextInputSpinDirection::Decrement) => input
                .text()
                .trim()
                .parse::<u64>()
                .ok()
                .and_then(|value| value.checked_sub(1))
                .map(|value| value.to_string()),
            (TextSettingKind::Int, TextInputSpinDirection::Increment) => input
                .text()
                .trim()
                .parse::<i64>()
                .ok()
                .and_then(|value| value.checked_add(1))
                .map(|value| value.to_string()),
            (TextSettingKind::Int, TextInputSpinDirection::Decrement) => input
                .text()
                .trim()
                .parse::<i64>()
                .ok()
                .and_then(|value| value.checked_sub(1))
                .map(|value| value.to_string()),
        };

        let Some(next_text) = next_text else {
            return false;
        };

        if next_text == input.text() {
            return false;
        }

        input.select_all();
        input.replace_selection(&next_text);
        true
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TextSettingKind {
    String,
    UInt,
    Int,
}

impl TextSettingKind {
    pub fn current_value(
        self,
        current_value: &Value,
        handle: &TextInputHandle<SettingTextChrome>,
    ) -> Option<Value> {
        let next_value = self.parse_value(&handle.text()).ok()?;
        (current_value != &next_value).then_some(next_value)
    }

    pub fn has_invalid_input(
        self,
        current_value: &Value,
        handle: &TextInputHandle<SettingTextChrome>,
    ) -> bool {
        match (self, current_value) {
            (Self::String, Value::String(_))
            | (Self::UInt, Value::UInt(_))
            | (Self::Int, Value::Int(_)) => self.parse_value(&handle.text()).is_err(),
            _ => false,
        }
    }

    fn parse_value(self, text: &str) -> Result<Value, ()> {
        match self {
            Self::String => Ok(Value::String(text.to_owned())),
            Self::UInt => text.trim().parse::<u64>().map(Value::UInt).map_err(|_| ()),
            Self::Int => text.trim().parse::<i64>().map(Value::Int).map_err(|_| ()),
        }
    }
}

pub fn setting_text_input_handle(
    value: String,
    placeholder: impl Into<String>,
    kind: TextSettingKind,
    appearance: Appearance,
) -> TextInputHandle<SettingTextChrome> {
    TextInputHandle::new(
        SettingTextChrome {
            placeholder: placeholder.into(),
            style: setting_text_input_style(kind, appearance),
            kind,
        },
        value,
        false,
    )
}

fn setting_text_input_style(kind: TextSettingKind, appearance: Appearance) -> TextInputStyle {
    let mut style = appearance.text_input_style(FONT_SIZE_CONTROL);
    style.label_font_size = FONT_SIZE_HIDDEN;
    style.padding_x = 10.0;
    style.padding_y = 4.0;

    // Numbers are right-aligned with equally wide digits, so a value keeps
    // its place while it is typed or spun.
    (style.single_line_text_align, style.number_spacing) = match kind {
        TextSettingKind::String => (TextInputSingleLineAlign::Start, NumberSpacing::Proportional),
        TextSettingKind::UInt | TextSettingKind::Int => {
            (TextInputSingleLineAlign::End, NumberSpacing::Tabular)
        }
    };

    style
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numeric_settings_line_their_digits_up_and_text_settings_do_not() {
        for appearance in [Appearance::Dark, Appearance::Light] {
            for kind in [TextSettingKind::UInt, TextSettingKind::Int] {
                let style = setting_text_input_style(kind, appearance);
                assert_eq!(style.number_spacing, NumberSpacing::Tabular);
                assert!(style.single_line_text_align == TextInputSingleLineAlign::End);
            }

            let text = setting_text_input_style(TextSettingKind::String, appearance);
            assert_eq!(text.number_spacing, NumberSpacing::Proportional);
        }
    }
}
