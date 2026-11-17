//! Existing setting-handle bindings, change extraction and validation queries.
//!
//! Callers keep binding indices aligned with the supplied description and invoke
//! handle access on the UI thread. Embedding windows apply returned values and
//! surface localized errors; this module owns no window workflow. Background-image
//! extraction may populate the optional image cache.

use crate::{
    hotkey::HotkeyDisplayResolver,
    windows::settings_table::{
        ColorPickerHandle, DropdownHandle, DropdownSettingKind, HotkeyButtonHandle, ImageCache,
        ImageSelectButtonHandle, ModifiersState, SettingTextChrome, SettingsDescription,
        TextInputHandle, TextSettingKind, ToggleHandle, Value,
        background::settings_color_from_color_value, font::FontBinding, gradient::GradientBinding,
        hotkey_from_key_event, layout_background::LayoutBackgroundBinding,
        optional_text::OptionalTextBinding,
    },
};
use livesplit_gui::input::KeyEvent;

// Keep the closed setting vocabulary here, while compound controls own their
// retained choices and extraction. Primitive handles need no additional controller
// layer; embedding windows remain responsible for applying changes and errors.
pub enum SettingBinding {
    Bool {
        index: usize,
        handle: ToggleHandle,
    },
    Text {
        index: usize,
        kind: TextSettingKind,
        handle: TextInputHandle<SettingTextChrome>,
    },
    OptionalText {
        index: usize,
        control: OptionalTextBinding,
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
    Font {
        index: usize,
        control: FontBinding,
    },
    Gradient {
        index: usize,
        control: GradientBinding,
    },
    LayoutBackground {
        index: usize,
        control: LayoutBackgroundBinding,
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

/// An image row of a settings panel, by its setting's index.
///
/// Rebuilding a panel, as theme and language changes do, replaces its rows'
/// handles but keeps their indices, and an image chooser can be open across
/// such a rebuild. The chosen image would be selected in a handle no row
/// shows anymore, so requests that outlive a rebuild name the row instead.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImageRow(usize);

/// The row of `bindings` that shows `handle`.
pub fn image_row(
    bindings: &[SettingBinding],
    handle: &ImageSelectButtonHandle,
) -> Option<ImageRow> {
    bindings
        .iter()
        .find(|binding| binding.image() == Some(handle))
        .map(|binding| ImageRow(binding.index()))
}

/// Select an image file's bytes in `row` as `bindings` show it now. Returns
/// whether the selection changed, or `None` if no image row has that index.
pub fn select_image(bindings: &[SettingBinding], row: ImageRow, bytes: Vec<u8>) -> Option<bool> {
    let handle = bindings
        .iter()
        .filter(|binding| binding.index() == row.0)
        .find_map(SettingBinding::image)?;
    Some(handle.select_image_bytes(bytes))
}

impl SettingBinding {
    /// The image this row selects, for the rows that select one.
    pub fn image(&self) -> Option<&ImageSelectButtonHandle> {
        match self {
            Self::LayoutBackground { control, .. } => Some(&control.image),
            _ => None,
        }
    }

    /// Refresh native key labels in place; unrelated setting kinds are unchanged.
    pub fn set_hotkey_display_resolver(&self, resolver: Option<HotkeyDisplayResolver>) {
        if let Self::Hotkey { handle, .. } = self {
            handle.set_display_resolver(resolver);
        }
    }

    pub const fn index(&self) -> usize {
        match self {
            Self::Bool { index, .. }
            | Self::Text { index, .. }
            | Self::OptionalText { index, .. }
            | Self::Comparison { index, .. }
            | Self::CustomVariable { index, .. }
            | Self::Font { index, .. }
            | Self::Gradient { index, .. }
            | Self::LayoutBackground { index, .. }
            | Self::Dropdown { index, .. }
            | Self::Color { index, .. }
            | Self::OptionalColor { index, .. }
            | Self::Hotkey { index, .. } => *index,
        }
    }

    pub fn current_value(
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
            Self::OptionalText { control, .. } => control.current_value(&field.value),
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
            Self::Font { control, .. } => control.current_value(&field.value),
            Self::Gradient { control, .. } => control.current_value(&field.value),
            Self::LayoutBackground { control, .. } => {
                control.current_value(&field.value, image_cache)
            }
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

    pub fn has_invalid_input(&self, description: &SettingsDescription) -> bool {
        let Some(field) = description.fields.get(self.index()) else {
            return false;
        };

        match self {
            Self::Text { kind, handle, .. } => kind.has_invalid_input(&field.value, handle),
            Self::Comparison { .. } => false,
            Self::CustomVariable { .. } => false,
            Self::OptionalText { control, .. } => control.has_invalid_input(),
            Self::LayoutBackground { control, .. } => control.has_invalid_input(),
            _ => false,
        }
    }

    pub fn is_recording_hotkey(&self) -> bool {
        matches!(self, Self::Hotkey { handle, .. } if handle.recording())
    }

    pub fn record_hotkey_input(&self, event: &KeyEvent, modifiers: ModifiersState) -> bool {
        match self {
            Self::Hotkey { handle, .. } if handle.recording() => {
                hotkey_from_key_event(event, modifiers)
                    .is_some_and(|hotkey| handle.set_value(Some(hotkey)))
            }
            _ => false,
        }
    }
}
