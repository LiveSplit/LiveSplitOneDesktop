//! Text-setting chrome, numeric parsing/spinning and existing input styling.
//!
//! Rows supply text, placeholder, kind and captured appearance; bindings query
//! changes/validation. Chrome never samples preferences during painting.
//! This module does not apply settings or create native windows. Handles remain
//! on the UI thread, and integer parsing and spinning respect the
//! setting's bounds and committed text.

use crate::localization::{Label, resolve};
use livesplit_core::{Lang, settings::Value};
use livesplit_gui::{
    text_input::{
        TextInput, TextInputCaption, TextInputContent, TextInputSpinButtons,
        TextInputSpinDirection, TextInputStyle,
    },
    theme::{Appearance, FONT_SIZE_CONTROL, FONT_SIZE_HIDDEN},
    widgets::{TextInputChrome, TextInputHandle},
};
use std::num::{IntErrorKind, ParseIntError};

#[derive(Clone)]
pub struct SettingTextChrome {
    placeholder: String,
    style: TextInputStyle,
    kind: TextSettingKind,
    lang: Lang,
    error: Option<&'static str>,
}

impl TextInputChrome for SettingTextChrome {
    fn caption(&self) -> TextInputCaption<'_> {
        TextInputCaption::Placeholder(&self.placeholder)
    }

    fn validation_error(&self) -> Option<&str> {
        self.error
    }

    fn style(&self, _input: &TextInput) -> TextInputStyle {
        let mut style = self.style.clone();
        style.invalid = self.error.is_some();
        style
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

impl SettingTextChrome {
    /// The host reads drafts when synchronizing edited controls. Keep the
    /// correction from that same parse so accessibility and drawing describe
    /// the draft even when it cannot replace the last committed value.
    fn read_draft(&mut self, text: &str) -> Option<Value> {
        match self.kind {
            TextSettingKind::String => Some(Value::String(text.to_owned())),
            TextSettingKind::UInt => self.read_unsigned(text).map(Value::UInt),
            TextSettingKind::Int => self.validate(text.trim().parse::<i64>()).map(Value::Int),
        }
    }

    /// Validate a mandatory or enabled optional unsigned draft at its binding.
    pub fn read_unsigned(&mut self, text: &str) -> Option<u64> {
        self.validate(text.trim().parse::<u64>())
    }

    fn validate<T>(&mut self, result: Result<T, ParseIntError>) -> Option<T> {
        self.error = result.as_ref().err().map(|error| self.correction(error));
        result.ok()
    }

    fn correction(&self, error: &ParseIntError) -> &'static str {
        // The settings schema describes integer types, not component-specific
        // limits. Give an overflow correction without promising that a type's
        // maximum or minimum would be meaningful for the component.
        let label = match error.kind() {
            IntErrorKind::PosOverflow => Label::EnterSmallerInteger,
            IntErrorKind::NegOverflow => Label::EnterLargerInteger,
            _ if self.kind == TextSettingKind::UInt => Label::EnterUnsignedInteger,
            _ => Label::EnterInteger,
        };
        resolve(label, self.lang)
    }

    /// Read the current setting and refresh its field feedback even when the
    /// draft is invalid or equals the previously committed value.
    pub fn read_value(handle: &TextInputHandle<Self>) -> Option<Value> {
        handle.with_field_mut(|field| field.data.read_draft(field.input.text()))
    }
}

impl TextSettingKind {
    pub fn has_invalid_input(
        self,
        current_value: &Value,
        handle: &TextInputHandle<SettingTextChrome>,
    ) -> bool {
        matches!(
            (self, current_value),
            (Self::UInt, Value::UInt(_)) | (Self::Int, Value::Int(_))
        ) && SettingTextChrome::read_value(handle).is_none()
    }
}

pub fn setting_text_input_handle(
    value: String,
    placeholder: impl Into<String>,
    kind: TextSettingKind,
    appearance: Appearance,
    lang: Lang,
) -> TextInputHandle<SettingTextChrome> {
    let mut chrome = SettingTextChrome {
        placeholder: placeholder.into(),
        style: setting_text_input_style(kind, appearance),
        kind,
        lang,
        error: None,
    };
    if kind != TextSettingKind::String {
        // An optional override can reveal its retained empty draft before the
        // host next synchronizes it. Initialize its feedback at construction.
        chrome.read_draft(&value);
    }
    let handle = TextInputHandle::new(chrome, value, false);
    handle.with_field_mut(|field| {
        field
            .input
            .set_numeric_input(kind != TextSettingKind::String)
    });
    handle
}

fn setting_text_input_style(kind: TextSettingKind, appearance: Appearance) -> TextInputStyle {
    let mut style = appearance.text_input_style(FONT_SIZE_CONTROL);
    style.label_font_size = FONT_SIZE_HIDDEN;
    style.padding_x = 10.0;
    style.padding_y = 4.0;

    style.content = match kind {
        TextSettingKind::String => TextInputContent::Text,
        TextSettingKind::UInt | TextSettingKind::Int => TextInputContent::Number,
    };

    style
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numeric_drafts_share_feedback_with_the_value_parser() {
        use crate::localization::SUPPORTED_LANGUAGES;

        for &lang in SUPPORTED_LANGUAGES {
            for (kind, format_hint, overflow, original) in [
                (
                    TextSettingKind::UInt,
                    Label::EnterUnsignedInteger,
                    "18446744073709551616",
                    Value::UInt(2),
                ),
                (
                    TextSettingKind::Int,
                    Label::EnterInteger,
                    "9223372036854775808",
                    Value::Int(2),
                ),
            ] {
                let handle =
                    setting_text_input_handle("2".into(), "", kind, Appearance::Light, lang);
                for (draft, expected) in [
                    ("", Some(format_hint)),
                    ("1.5", Some(format_hint)),
                    (overflow, Some(Label::EnterSmallerInteger)),
                    (
                        "-9223372036854775809",
                        Some(if kind == TextSettingKind::Int {
                            Label::EnterLargerInteger
                        } else {
                            Label::EnterUnsignedInteger
                        }),
                    ),
                    (" 2 ", None),
                ] {
                    handle.with_field_mut(|field| field.input.replace_text(draft));
                    let parsed = SettingTextChrome::read_value(&handle);
                    assert!(
                        parsed.as_ref() == expected.is_none().then_some(&original),
                        "draft {draft}"
                    );
                    handle.with_field_mut(|field| {
                        assert_eq!(
                            field.data.validation_error(),
                            expected.map(|label| resolve(label, lang))
                        );
                        assert_eq!(field.data.style(&field.input).invalid, expected.is_some());
                    });
                }
            }
        }
    }

    #[test]
    fn numeric_settings_line_their_digits_up_and_text_settings_do_not() {
        for appearance in [Appearance::Dark, Appearance::Light] {
            for kind in [TextSettingKind::UInt, TextSettingKind::Int] {
                let style = setting_text_input_style(kind, appearance);
                assert_eq!(style.content, TextInputContent::Number);
            }

            let text = setting_text_input_style(TextSettingKind::String, appearance);
            assert_eq!(text.content, TextInputContent::Text);
        }
    }
}
