//! Retained optional string/unsigned controls and their extraction/validation.
//!
//! Rows own widget composition and supply localized placeholders plus captured
//! appearance. Callers keep these handles on the UI thread and apply returned
//! values themselves. Disabling an override hides its draft without clearing it;
//! only enabled unsigned drafts participate in validation.

use super::text::setting_text_input_handle;
use super::{Appearance, SettingTextChrome, TextInputHandle, TextSettingKind, ToggleHandle, Value};

enum OptionalTextKind {
    String,
    UInt,
}

/// The closed kind keeps optional integers on their existing unsigned parse path,
/// while both kinds share retained visibility and text controls. No window or
/// setting-description snapshot is retained across an edit.
pub(in crate::windows) struct OptionalTextBinding {
    kind: OptionalTextKind,
    pub(super) enabled: ToggleHandle,
    pub(super) handle: TextInputHandle<SettingTextChrome>,
}

impl OptionalTextBinding {
    pub(super) fn string(value: Option<&str>, placeholder: &str, appearance: Appearance) -> Self {
        Self::new(
            OptionalTextKind::String,
            value.is_some(),
            value.unwrap_or_default().to_owned(),
            placeholder,
            appearance,
        )
    }

    pub(super) fn uint(value: Option<u64>, placeholder: &str, appearance: Appearance) -> Self {
        Self::new(
            OptionalTextKind::UInt,
            value.is_some(),
            value.map(|value| value.to_string()).unwrap_or_default(),
            placeholder,
            appearance,
        )
    }

    fn new(
        kind: OptionalTextKind,
        enabled: bool,
        value: String,
        placeholder: &str,
        appearance: Appearance,
    ) -> Self {
        let text_kind = match kind {
            OptionalTextKind::String => TextSettingKind::String,
            OptionalTextKind::UInt => TextSettingKind::UInt,
        };
        Self {
            kind,
            enabled: ToggleHandle::new(enabled),
            handle: setting_text_input_handle(value, placeholder, text_kind, appearance),
        }
    }

    pub(super) fn current_value(&self, current: &Value) -> Option<Value> {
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
                    self.handle
                        .text()
                        .trim()
                        .parse::<u64>()
                        .ok()
                        .filter(|next| current != &Some(*next))
                        .map(|next| Value::OptionalUInt(Some(next)))
                }
            }
            _ => None,
        }
    }

    pub(super) fn has_invalid_input(&self) -> bool {
        matches!(self.kind, OptionalTextKind::UInt)
            && self.enabled.get()
            && self.handle.text().trim().parse::<u64>().is_err()
    }
}
