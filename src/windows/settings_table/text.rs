//! Text-setting chrome, numeric parsing/spinning and existing input styling.
//!
//! Rows supply text, placeholder, kind and captured appearance; bindings query
//! changes/validation. Chrome never samples preferences during painting.
//! This module does not apply settings or create native windows. Handles remain
//! on the UI thread, and integer parsing/spinning retains its original bounds and
//! committed-text behavior.

use super::{
    Appearance, FONT_SIZE_CONTROL, FONT_SIZE_HIDDEN, TextInput, TextInputChrome, TextInputHandle,
    TextInputSpinButtons, TextInputSpinDirection, TextInputStyle, Value,
};

#[derive(Clone)]
pub(in crate::windows) struct SettingTextChrome {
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
pub(in crate::windows) enum TextSettingKind {
    String,
    UInt,
    Int,
}

impl TextSettingKind {
    pub(super) fn current_value(
        self,
        current_value: &Value,
        handle: &TextInputHandle<SettingTextChrome>,
    ) -> Option<Value> {
        let next_value = self.parse_value(&handle.text()).ok()?;
        (current_value != &next_value).then_some(next_value)
    }

    pub(super) fn has_invalid_input(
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

pub(super) fn setting_text_input_handle(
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
    style.single_line_text_align = match kind {
        TextSettingKind::String => livesplit_gui::text_input::TextInputSingleLineAlign::Start,
        TextSettingKind::UInt | TextSettingKind::Int => {
            livesplit_gui::text_input::TextInputSingleLineAlign::End
        }
    };
    style
}
