//! Layout-background controls, image extraction and validation.
//!
//! The row owns visibility and widget composition; embedding windows apply values
//! and display errors. Callers preserve UI-thread handle access and provide the
//! current schema value, language and optional image cache explicitly. Image-cache
//! publication happens before percentage parsing.

use crate::windows::settings_table::{
    Appearance, ImageCache, ImageId, ImageSelectButtonHandle, Label, Lang, SettingTextChrome,
    SettingsLayoutBackground, TextInputHandle, TextSettingKind, Value,
    background::{
        LayoutBackgroundControlValues, LayoutBackgroundPercentageField,
        LayoutBackgroundSettingKind, layout_background_color_handles, layout_background_image_id,
        layout_background_percentage, layout_background_value_from_controls, parse_percentage_text,
    },
    gradient::GradientControls,
    text::setting_text_input_handle,
    tr,
};

pub struct LayoutBackgroundBinding {
    pub colors: GradientControls,
    pub image: ImageSelectButtonHandle,
    pub brightness: TextInputHandle<SettingTextChrome>,
    pub opacity: TextInputHandle<SettingTextChrome>,
    pub blur: TextInputHandle<SettingTextChrome>,
}

impl LayoutBackgroundBinding {
    pub fn new(
        value: SettingsLayoutBackground<ImageId>,
        lang: Lang,
        appearance: Appearance,
    ) -> Self {
        let percentage = |field, label| {
            let input = setting_text_input_handle(
                layout_background_percentage(value, field),
                "",
                TextSettingKind::UInt,
                appearance,
            );
            input.with_field_mut(|field| field.data.accessibility_label = tr(label, lang));
            input
        };

        Self {
            colors: GradientControls::new(
                LayoutBackgroundSettingKind::labels(lang),
                LayoutBackgroundSettingKind::from_background(value).index(),
                layout_background_color_handles(value),
            ),
            image: ImageSelectButtonHandle::new(layout_background_image_id(value)),
            brightness: percentage(
                LayoutBackgroundPercentageField::Brightness,
                Label::Brightness,
            ),
            opacity: percentage(LayoutBackgroundPercentageField::Opacity, Label::Opacity),
            blur: percentage(LayoutBackgroundPercentageField::Blur, Label::Blur),
        }
    }

    pub fn current_value(
        &self,
        current: &Value,
        image_cache: Option<&mut ImageCache>,
    ) -> Option<Value> {
        let Value::LayoutBackground(current) = current else {
            return None;
        };

        let next = layout_background_value_from_controls(LayoutBackgroundControlValues {
            selected_kind: self.colors.kind.selected_index()?,
            primary: self.colors.primary.get(),
            secondary: self.colors.secondary.get(),
            image: &self.image,
            brightness: &self.brightness.text(),
            opacity: &self.opacity.text(),
            blur: &self.blur.text(),
            image_cache,
        })?;
        (next != *current).then_some(Value::LayoutBackground(next))
    }

    pub fn has_invalid_input(&self) -> bool {
        self.colors.kind.selected_index().is_some_and(|selected| {
            matches!(
                LayoutBackgroundSettingKind::from_index(selected),
                Some(LayoutBackgroundSettingKind::Image)
            )
        }) && [
            self.brightness.text(),
            self.opacity.text(),
            self.blur.text(),
        ]
        .into_iter()
        .any(|text| parse_percentage_text(&text).is_none())
    }
}
