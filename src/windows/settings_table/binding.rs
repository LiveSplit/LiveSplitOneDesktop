//! Existing setting-handle bindings, change extraction and validation queries.
//!
//! Callers keep binding indices aligned with the supplied description and invoke
//! handle access on the UI thread. Embedding windows apply returned values and
//! surface localized errors; this module owns no window workflow. Background-image
//! extraction retains its existing optional image-cache side effect.

use super::background::{
    LayoutBackgroundControlValues, LayoutBackgroundSettingKind, delta_gradient_value_from_controls,
    gradient_value_from_controls, layout_background_value_from_controls,
    list_gradient_value_from_controls, parse_percentage_text, settings_color_from_color_value,
};
use super::font::{font_stretch_from_index, font_style_from_index, font_weight_from_index};
use super::{
    ColorPickerHandle, DropdownHandle, DropdownSettingKind, HotkeyButtonHandle, ImageCache,
    ImageSelectButtonHandle, Label, Lang, ModifiersState, SettingTextChrome, SettingsDescription,
    SettingsFont, TextInputHandle, TextSettingKind, ToggleHandle, Value, hotkey_from_key_event, tr,
};

// FIXME: `SettingBinding` is doing schema decoding, widget ownership, value
// extraction, and per-setting validation in one enum. It made the initial
// reusable table practical, but adding every new `Value` variant requires
// touching row construction, binding storage, extraction, visibility, and error
// reporting in lockstep. Introduce a typed row/controller abstraction so each
// setting kind owns its own controls and can be tested without a giant match.
pub(in crate::windows) enum SettingBinding {
    Bool {
        index: usize,
        handle: ToggleHandle,
    },
    Text {
        index: usize,
        kind: TextSettingKind,
        handle: TextInputHandle<SettingTextChrome>,
    },
    OptionalString {
        index: usize,
        enabled: ToggleHandle,
        handle: TextInputHandle<SettingTextChrome>,
    },
    Comparison {
        index: usize,
        handle: DropdownHandle,
        values: Vec<Option<String>>,
    },
    CustomVariable {
        index: usize,
        handle: DropdownHandle,
        values: Vec<String>,
    },
    OptionalUInt {
        index: usize,
        enabled: ToggleHandle,
        handle: TextInputHandle<SettingTextChrome>,
    },
    Font {
        index: usize,
        enabled: ToggleHandle,
        family: DropdownHandle,
        style: DropdownHandle,
        weight: DropdownHandle,
        stretch: DropdownHandle,
    },
    Gradient {
        index: usize,
        kind: DropdownHandle,
        primary: ColorPickerHandle,
        secondary: ColorPickerHandle,
    },
    ListGradient {
        index: usize,
        kind: DropdownHandle,
        primary: ColorPickerHandle,
        secondary: ColorPickerHandle,
    },
    DeltaGradient {
        index: usize,
        kind: DropdownHandle,
        primary: ColorPickerHandle,
        secondary: ColorPickerHandle,
    },
    LayoutBackground {
        index: usize,
        kind: DropdownHandle,
        primary: ColorPickerHandle,
        secondary: ColorPickerHandle,
        image: ImageSelectButtonHandle,
        brightness: TextInputHandle<SettingTextChrome>,
        opacity: TextInputHandle<SettingTextChrome>,
        blur: TextInputHandle<SettingTextChrome>,
    },
    Dropdown {
        index: usize,
        kind: DropdownSettingKind,
        handle: DropdownHandle,
    },
    Color {
        index: usize,
        handle: ColorPickerHandle,
    },
    OptionalColor {
        index: usize,
        enabled: ToggleHandle,
        handle: ColorPickerHandle,
    },
    Hotkey {
        index: usize,
        handle: HotkeyButtonHandle,
    },
}

impl SettingBinding {
    pub(in crate::windows) const fn index(&self) -> usize {
        match self {
            Self::Bool { index, .. }
            | Self::Text { index, .. }
            | Self::OptionalString { index, .. }
            | Self::Comparison { index, .. }
            | Self::CustomVariable { index, .. }
            | Self::OptionalUInt { index, .. }
            | Self::Font { index, .. }
            | Self::Gradient { index, .. }
            | Self::ListGradient { index, .. }
            | Self::DeltaGradient { index, .. }
            | Self::LayoutBackground { index, .. }
            | Self::Dropdown { index, .. }
            | Self::Color { index, .. }
            | Self::OptionalColor { index, .. }
            | Self::Hotkey { index, .. } => *index,
        }
    }

    pub(in crate::windows) fn current_value(
        &self,
        description: &SettingsDescription,
        image_cache: Option<&mut ImageCache>,
    ) -> Option<Value> {
        let field = description.fields.get(self.index())?;
        match self {
            Self::Bool { handle, .. } => match &field.value {
                Value::Bool(current) => {
                    let next = handle.get();
                    (next != *current).then_some(Value::Bool(next))
                }
                _ => None,
            },
            Self::Text { kind, handle, .. } => kind.current_value(&field.value, handle),
            Self::OptionalString {
                enabled, handle, ..
            } => match &field.value {
                Value::OptionalString(current) => {
                    if !enabled.get() {
                        current.is_some().then_some(Value::OptionalString(None))
                    } else {
                        let next = handle.text();
                        (current.as_ref() != Some(&next))
                            .then_some(Value::OptionalString(Some(next)))
                    }
                }
                _ => None,
            },
            Self::Comparison { handle, values, .. } => match &field.value {
                Value::OptionalString(current) => {
                    let next = values.get(handle.selected_index()?)?.clone();
                    (current != &next).then_some(Value::OptionalString(next))
                }
                _ => None,
            },
            Self::CustomVariable { handle, values, .. } => match &field.value {
                Value::String(current) => {
                    let next = values.get(handle.selected_index()?)?.clone();
                    (current != &next).then_some(Value::String(next))
                }
                _ => None,
            },
            Self::OptionalUInt {
                enabled, handle, ..
            } => match &field.value {
                Value::OptionalUInt(current) => {
                    if !enabled.get() {
                        current.is_some().then_some(Value::OptionalUInt(None))
                    } else {
                        handle
                            .text()
                            .trim()
                            .parse::<u64>()
                            .ok()
                            .filter(|next| current != &Some(*next))
                            .map(|next| Value::OptionalUInt(Some(next)))
                    }
                }
                _ => None,
            },
            Self::Font {
                enabled,
                family,
                style,
                weight,
                stretch,
                ..
            } => match &field.value {
                Value::Font(current) => {
                    if !enabled.get() {
                        current.is_some().then_some(Value::Font(None))
                    } else {
                        let next = SettingsFont {
                            family: family.selected_text().unwrap_or_default(),
                            style: font_style_from_index(style.selected_index()?)?,
                            weight: font_weight_from_index(weight.selected_index()?)?,
                            stretch: font_stretch_from_index(stretch.selected_index()?)?,
                        };
                        (current.as_ref() != Some(&next)).then_some(Value::Font(Some(next)))
                    }
                }
                _ => None,
            },
            Self::Gradient {
                kind,
                primary,
                secondary,
                ..
            } => match &field.value {
                Value::Gradient(current) => {
                    let next = gradient_value_from_controls(
                        kind.selected_index()?,
                        primary.get(),
                        secondary.get(),
                    )?;
                    (next != *current).then_some(Value::Gradient(next))
                }
                _ => None,
            },
            Self::ListGradient {
                kind,
                primary,
                secondary,
                ..
            } => match &field.value {
                Value::ListGradient(current) => {
                    let next = list_gradient_value_from_controls(
                        kind.selected_index()?,
                        primary.get(),
                        secondary.get(),
                    )?;
                    (next != *current).then_some(Value::ListGradient(next))
                }
                _ => None,
            },
            Self::DeltaGradient {
                kind,
                primary,
                secondary,
                ..
            } => match &field.value {
                Value::DeltaGradient(current) => {
                    let next = delta_gradient_value_from_controls(
                        kind.selected_index()?,
                        primary.get(),
                        secondary.get(),
                    )?;
                    (next != *current).then_some(Value::DeltaGradient(next))
                }
                _ => None,
            },
            Self::LayoutBackground {
                kind,
                primary,
                secondary,
                image,
                brightness,
                opacity,
                blur,
                ..
            } => match &field.value {
                Value::LayoutBackground(current) => {
                    let next =
                        layout_background_value_from_controls(LayoutBackgroundControlValues {
                            selected_kind: kind.selected_index()?,
                            primary: primary.get(),
                            secondary: secondary.get(),
                            image,
                            brightness: &brightness.text(),
                            opacity: &opacity.text(),
                            blur: &blur.text(),
                            image_cache,
                        })?;
                    (next != *current).then_some(Value::LayoutBackground(next))
                }
                _ => None,
            },
            Self::Dropdown { kind, handle, .. } => {
                kind.selected_index(&field.value)?;
                let next_value = kind.value_from_selected(handle.selected_index()?)?;
                (field.value != next_value).then_some(next_value)
            }
            Self::Color { handle, .. } => match &field.value {
                Value::Color(current) => {
                    let next = settings_color_from_color_value(handle.get());
                    (*current != next).then_some(Value::Color(next))
                }
                _ => None,
            },
            Self::OptionalColor {
                enabled, handle, ..
            } => match &field.value {
                Value::OptionalColor(current) => {
                    if !enabled.get() {
                        current.is_some().then_some(Value::OptionalColor(None))
                    } else {
                        let next = settings_color_from_color_value(handle.get());
                        (current.as_ref() != Some(&next))
                            .then_some(Value::OptionalColor(Some(next)))
                    }
                }
                _ => None,
            },
            Self::Hotkey { handle, .. } => match &field.value {
                Value::Hotkey(current) => {
                    let next = handle.value();
                    (next != *current).then_some(Value::Hotkey(next))
                }
                _ => None,
            },
        }
    }

    pub(in crate::windows) fn has_invalid_input(&self, description: &SettingsDescription) -> bool {
        let Some(field) = description.fields.get(self.index()) else {
            return false;
        };

        match self {
            Self::Text { kind, handle, .. } => kind.has_invalid_input(&field.value, handle),
            Self::Comparison { .. } => false,
            Self::CustomVariable { .. } => false,
            Self::OptionalUInt {
                enabled, handle, ..
            } => enabled.get() && handle.text().trim().parse::<u64>().is_err(),
            Self::LayoutBackground {
                kind,
                brightness,
                opacity,
                blur,
                ..
            } => {
                kind.selected_index().is_some_and(|selected| {
                    matches!(
                        LayoutBackgroundSettingKind::from_index(selected),
                        Some(LayoutBackgroundSettingKind::Image)
                    )
                }) && [brightness.text(), opacity.text(), blur.text()]
                    .into_iter()
                    .any(|text| parse_percentage_text(&text).is_none())
            }
            _ => false,
        }
    }

    pub(in crate::windows) fn is_recording_hotkey(&self) -> bool {
        matches!(self, Self::Hotkey { handle, .. } if handle.recording())
    }

    pub(in crate::windows) fn take_dialog_error(
        &self,
        lang: Option<Lang>,
    ) -> Option<(String, String)> {
        match self {
            Self::LayoutBackground { image, .. } => image.take_pending_error().map(|description| {
                (
                    tr(Label::FailedToOpenImageTitle, lang).to_owned(),
                    description,
                )
            }),
            _ => None,
        }
    }

    pub(in crate::windows) fn record_hotkey_input(
        &self,
        event: &livesplit_gui::winit::event::KeyEvent,
        modifiers: ModifiersState,
    ) -> bool {
        match self {
            Self::Hotkey { handle, .. } if handle.recording() => {
                hotkey_from_key_event(event, modifiers)
                    .is_some_and(|hotkey| handle.set_value(Some(hotkey)))
            }
            _ => false,
        }
    }
}
