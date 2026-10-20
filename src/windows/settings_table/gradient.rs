//! Retained color controls and value extraction for the three gradient families.
//!
//! Row builders own widget composition and visibility; these controllers own the
//! shared selection/color handles and serialized-value policy. Callers supply
//! language at construction and access handles only on the UI thread. Reading an
//! unchanged or mismatched value reports no update and never replaces controls.

use super::{
    ColorPickerHandle, ColorValue, DropdownHandle, Lang, SettingsDeltaGradient, SettingsGradient,
    SettingsListGradient, Value,
    background::{
        DeltaGradientSettingKind, GradientSettingKind, ListGradientSettingKind,
        delta_gradient_color_handles, delta_gradient_value_from_controls, gradient_color_handles,
        gradient_value_from_controls, list_gradient_color_handles,
        list_gradient_value_from_controls,
    },
};

/// Shared retained storage, also used by layout backgrounds. Hidden controls
/// remain mounted so switching a variant preserves both edited color values.
pub(super) struct GradientControls {
    pub(super) kind: DropdownHandle,
    pub(super) primary: ColorPickerHandle,
    pub(super) secondary: ColorPickerHandle,
}

impl GradientControls {
    pub(super) fn new(
        labels: Vec<&'static str>,
        selected: usize,
        colors: (ColorValue, ColorValue),
    ) -> Self {
        Self {
            kind: DropdownHandle::new(labels, Some(selected)),
            primary: ColorPickerHandle::new(colors.0),
            secondary: ColorPickerHandle::new(colors.1),
        }
    }

    fn read<T>(
        &self,
        convert: impl FnOnce(usize, ColorValue, ColorValue) -> Option<T>,
    ) -> Option<T> {
        convert(
            self.kind.selected_index()?,
            self.primary.get(),
            self.secondary.get(),
        )
    }
}

enum GradientFamily {
    Gradient,
    List,
    Delta,
}

/// The closed family tag selects conversion policy while every family shares
/// the same retained controls. It adds no trait object or allocation per query.
pub(in crate::windows) struct GradientBinding {
    family: GradientFamily,
    pub(super) controls: GradientControls,
}

impl GradientBinding {
    pub(super) fn gradient(value: SettingsGradient, lang: Lang) -> Self {
        Self {
            family: GradientFamily::Gradient,
            controls: GradientControls::new(
                GradientSettingKind::labels(lang),
                GradientSettingKind::from_gradient(value).index(),
                gradient_color_handles(value),
            ),
        }
    }

    pub(super) fn list(value: SettingsListGradient, lang: Lang) -> Self {
        Self {
            family: GradientFamily::List,
            controls: GradientControls::new(
                ListGradientSettingKind::labels(lang),
                ListGradientSettingKind::from_gradient(value).index(),
                list_gradient_color_handles(value),
            ),
        }
    }

    pub(super) fn delta(value: SettingsDeltaGradient, lang: Lang) -> Self {
        Self {
            family: GradientFamily::Delta,
            controls: GradientControls::new(
                DeltaGradientSettingKind::labels(lang),
                DeltaGradientSettingKind::from_gradient(value).index(),
                delta_gradient_color_handles(value),
            ),
        }
    }

    pub(super) fn current_value(&self, current: &Value) -> Option<Value> {
        let next = match (&self.family, current) {
            (GradientFamily::Gradient, Value::Gradient(_)) => {
                Value::Gradient(self.controls.read(gradient_value_from_controls)?)
            }
            (GradientFamily::List, Value::ListGradient(_)) => {
                Value::ListGradient(self.controls.read(list_gradient_value_from_controls)?)
            }
            (GradientFamily::Delta, Value::DeltaGradient(_)) => {
                Value::DeltaGradient(self.controls.read(delta_gradient_value_from_controls)?)
            }
            _ => return None,
        };
        (&next != current).then_some(next)
    }
}
