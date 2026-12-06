//! Existing setting-handle bindings, change extraction and validation queries.
//!
//! Callers query a binding against the same description its panel was built
//! from, since a binding names its setting by position there, and invoke
//! handle access on the UI thread. Embedding windows apply returned values and
//! surface localized errors; this module owns no window workflow. Background-image
//! extraction may populate the optional image cache.

pub mod dropdown;
pub mod font;
pub mod optional_text;
pub mod text;

use crate::{
    timer::hotkeys::HotkeyDisplayResolver,
    ui::settings_table::{
        DropdownSettingKind, ImageSelectButtonHandle, SettingTextChrome, TextSettingKind,
        bindings::{font::FontBinding, optional_text::OptionalTextBinding},
        controls::hotkey_button::HotkeyButtonHandle,
        fills::{
            color_conversion::settings_color_from_color_value, gradient::GradientBinding,
            layout_background::LayoutBackgroundBinding, optional_color::OptionalColorBinding,
        },
    },
};
use livesplit_core::settings::{ImageCache, SettingsDescription, Value};
use livesplit_gui::{
    input::{KeyEvent, ModifiersState},
    widgets::{ColorPickerHandle, DropdownHandle, TextInputHandle, ToggleHandle},
};

/// The retained control of one setting row, by the row's position in its
/// settings description.
///
/// livesplit-core identifies a setting only by its position in the
/// description it supplied, and applies changes by that position. Panel
/// construction pairs each control with the position it enumerated, once, so
/// no row builder or control has to carry or repeat it.
pub struct SettingBinding {
    pub index: usize,
    pub control: SettingControl,
}

// Keep the closed setting vocabulary here, while compound controls own their
// retained choices and extraction. Primitive handles need no additional controller
// layer; embedding windows remain responsible for applying changes and errors.
pub enum SettingControl {
    Bool {
        handle: ToggleHandle,
    },
    Text {
        kind: TextSettingKind,
        handle: TextInputHandle<SettingTextChrome>,
    },
    OptionalText {
        control: OptionalTextBinding,
    },
    Comparison {
        handle: DropdownHandle,
        values: Vec<Option<String>>,
    },
    CustomVariable {
        handle: DropdownHandle,
        values: Vec<String>,
    },
    Font {
        control: FontBinding,
    },
    Gradient {
        control: GradientBinding,
    },
    LayoutBackground {
        control: LayoutBackgroundBinding,
    },
    Dropdown {
        kind: DropdownSettingKind,
        handle: DropdownHandle,
    },
    Color {
        handle: ColorPickerHandle,
    },
    OptionalColor {
        control: OptionalColorBinding,
    },
    Hotkey {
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
        .map(|binding| ImageRow(binding.index))
}

impl ImageRow {
    /// Resolve the live row after a native chooser yields the UI thread. Both
    /// the image and the panel's return address belong to this generation.
    pub fn resolve(self, bindings: &[SettingBinding]) -> Option<&LayoutBackgroundBinding> {
        bindings.iter().find_map(|binding| match &binding.control {
            SettingControl::LayoutBackground { control } if binding.index == self.0 => {
                Some(control)
            }
            _ => None,
        })
    }
}

impl SettingBinding {
    /// The image this row selects, for the rows that select one.
    pub fn image(&self) -> Option<&ImageSelectButtonHandle> {
        match &self.control {
            SettingControl::LayoutBackground { control } => Some(&control.image),
            _ => None,
        }
    }

    /// Refresh native key labels in place; unrelated setting kinds are unchanged.
    pub fn set_hotkey_display_resolver(&self, resolver: Option<HotkeyDisplayResolver>) {
        if let SettingControl::Hotkey { handle } = &self.control {
            handle.set_display_resolver(resolver);
        }
    }

    pub fn current_value(
        &self,
        description: &SettingsDescription,
        image_cache: Option<&mut ImageCache>,
    ) -> Option<Value> {
        self.control
            .current_value(&description.fields.get(self.index)?.value, image_cache)
    }

    pub fn has_invalid_input(&self, description: &SettingsDescription) -> bool {
        description
            .fields
            .get(self.index)
            .is_some_and(|field| self.control.has_invalid_input(&field.value))
    }

    /// Returns a redraw decision when this binding owns keyboard capture.
    pub fn record_hotkey_input(&self, event: &KeyEvent, modifiers: ModifiersState) -> Option<bool> {
        match &self.control {
            SettingControl::Hotkey { handle } => handle.record_key(event, modifiers),
            _ => None,
        }
    }
}

impl SettingControl {
    /// The value this control now holds, if it differs from `current`, the
    /// value the description supplied for its setting.
    fn current_value(
        &self,
        current: &Value,
        image_cache: Option<&mut ImageCache>,
    ) -> Option<Value> {
        match self {
            Self::Bool { handle } => match current {
                Value::Bool(current) => {
                    let next = handle.get();
                    (next != *current).then_some(Value::Bool(next))
                }
                _ => None,
            },
            Self::Text { handle, .. } => {
                let next = SettingTextChrome::read_value(handle)?;
                (*current != next).then_some(next)
            }
            Self::OptionalText { control } => control.current_value(current),
            Self::Comparison { handle, values } => match current {
                Value::OptionalString(current) => {
                    let next = values.get(handle.selected_index()?)?.clone();
                    (current != &next).then_some(Value::OptionalString(next))
                }
                _ => None,
            },
            Self::CustomVariable { handle, values } => match current {
                Value::String(current) => {
                    let next = values.get(handle.selected_index()?)?.clone();
                    (current != &next).then_some(Value::String(next))
                }
                _ => None,
            },
            Self::Font { control } => control.current_value(current),
            Self::Gradient { control } => control.current_value(current),
            Self::LayoutBackground { control } => control.current_value(current, image_cache),
            Self::Dropdown { kind, handle } => {
                kind.selected_index(current)?;
                let next_value = kind.value_from_selected(handle.selected_index()?)?;
                (*current != next_value).then_some(next_value)
            }
            Self::Color { handle } => match current {
                Value::Color(current) => {
                    let next = settings_color_from_color_value(handle.get());
                    (*current != next).then_some(Value::Color(next))
                }
                _ => None,
            },
            Self::OptionalColor { control } => control.current_value(current),
            Self::Hotkey { handle } => match current {
                Value::Hotkey(current) => {
                    let next = handle.value();
                    (next != *current).then_some(Value::Hotkey(next))
                }
                _ => None,
            },
        }
    }

    fn has_invalid_input(&self, current: &Value) -> bool {
        match self {
            Self::Text { kind, handle } => kind.has_invalid_input(current, handle),
            Self::OptionalText { control } => control.has_invalid_input(),
            _ => false,
        }
    }
}
