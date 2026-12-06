//! Retained optional string/unsigned controls and their extraction/validation.
//!
//! Rows own widget composition and supply the language plus captured
//! appearance. Callers keep these handles on the UI thread and apply returned
//! values themselves. Disabling an override hides its draft without clearing it;
//! only enabled unsigned drafts participate in validation.

use crate::{
    localization::{Label, resolve},
    ui::settings_table::{
        SettingTextChrome, TextSettingKind, bindings::text::setting_text_input_handle,
    },
};
use livesplit_core::{Lang, settings::Value};
use livesplit_gui::{
    theme::Appearance,
    widgets::{TextInputHandle, ToggleHandle},
};

enum OptionalTextKind {
    String,
    UInt,
}

/// The closed kind keeps optional integers on their existing unsigned parse path,
/// while both kinds share retained visibility and text controls. No window or
/// setting-description snapshot is retained across an edit.
pub struct OptionalTextBinding {
    kind: OptionalTextKind,
    pub enabled: ToggleHandle,
    pub handle: TextInputHandle<SettingTextChrome>,
}

impl OptionalTextBinding {
    pub fn string(value: Option<&str>, lang: Lang, appearance: Appearance) -> Self {
        Self::new(
            OptionalTextKind::String,
            value.is_some(),
            value.unwrap_or_default().to_owned(),
            lang,
            appearance,
        )
    }

    pub fn uint(value: Option<u64>, lang: Lang, appearance: Appearance) -> Self {
        Self::new(
            OptionalTextKind::UInt,
            value.is_some(),
            value.map(|value| value.to_string()).unwrap_or_default(),
            lang,
            appearance,
        )
    }

    fn new(
        kind: OptionalTextKind,
        enabled: bool,
        value: String,
        lang: Lang,
        appearance: Appearance,
    ) -> Self {
        let text_kind = match kind {
            OptionalTextKind::String => TextSettingKind::String,
            OptionalTextKind::UInt => TextSettingKind::UInt,
        };

        Self {
            kind,
            enabled: ToggleHandle::new(enabled),
            handle: setting_text_input_handle(
                value,
                resolve(Label::Automatic, lang),
                text_kind,
                appearance,
                lang,
            ),
        }
    }

    pub fn current_value(&self, current: &Value) -> Option<Value> {
        match (&self.kind, current) {
            (OptionalTextKind::String, Value::OptionalString(current)) => {
                if !self.enabled.get() {
                    current.is_some().then_some(Value::OptionalString(None))
                } else {
                    let next = self.handle.text();
                    (current.as_ref() != Some(&next)).then_some(Value::OptionalString(Some(next)))
                }
            }
            (OptionalTextKind::UInt, Value::OptionalUInt(current)) => {
                if !self.enabled.get() {
                    current.is_some().then_some(Value::OptionalUInt(None))
                } else {
                    let next = self.read_unsigned()?;
                    (current != &Some(next)).then_some(Value::OptionalUInt(Some(next)))
                }
            }
            _ => None,
        }
    }

    pub fn has_invalid_input(&self) -> bool {
        matches!(self.kind, OptionalTextKind::UInt)
            && self.enabled.get()
            && self.read_unsigned().is_none()
    }

    fn read_unsigned(&self) -> Option<u64> {
        self.handle
            .with_field_mut(|field| field.data.read_unsigned(field.input.text()))
    }
}
