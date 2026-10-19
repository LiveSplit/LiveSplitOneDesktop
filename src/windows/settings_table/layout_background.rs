//! Layout-background controls, image extraction, validation and pending errors.
//!
//! The row owns visibility and widget composition; embedding windows apply values
//! and display errors. Callers preserve UI-thread handle access and provide the
//! current schema value, language and optional image cache explicitly. Image-cache
//! publication retains its existing order before percentage parsing.

use super::background::{
    LayoutBackgroundControlValues, LayoutBackgroundPercentageField, LayoutBackgroundSettingKind,
    layout_background_color_handles, layout_background_image_id, layout_background_percentage,
    layout_background_value_from_controls, parse_percentage_text,
};
use super::gradient::GradientControls;
use super::text::setting_text_input_handle;
use super::{
    Appearance, ImageCache, ImageId, ImageSelectButtonHandle, Label, Lang, SettingTextChrome,
    SettingsLayoutBackground, TextInputHandle, TextSettingKind, Value, tr,
};

pub(in crate::windows) struct LayoutBackgroundBinding {
    pub(super) colors: GradientControls,
    pub(super) image: ImageSelectButtonHandle,
    pub(super) brightness: TextInputHandle<SettingTextChrome>,
    pub(super) opacity: TextInputHandle<SettingTextChrome>,
    pub(super) blur: TextInputHandle<SettingTextChrome>,
}

impl LayoutBackgroundBinding {
    pub(super) fn new(
        value: SettingsLayoutBackground<ImageId>,
        lang: Lang,
        appearance: Appearance,
    ) -> Self {
        let percentage = |field| {
            setting_text_input_handle(
                layout_background_percentage(value, field),
                "",
                TextSettingKind::UInt,
                appearance,
            )
        };
        Self {
            colors: GradientControls::new(
                LayoutBackgroundSettingKind::labels(lang),
                LayoutBackgroundSettingKind::from_background(value).index(),
                layout_background_color_handles(value),
            ),
            image: ImageSelectButtonHandle::new(layout_background_image_id(value)),
            brightness: percentage(LayoutBackgroundPercentageField::Brightness),
            opacity: percentage(LayoutBackgroundPercentageField::Opacity),
            blur: percentage(LayoutBackgroundPercentageField::Blur),
        }
    }

    pub(super) fn current_value(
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

    pub(super) fn has_invalid_input(&self) -> bool {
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

    pub(super) fn take_dialog_error(&self, lang: Lang) -> Option<(String, String)> {
        self.image.take_pending_error().map(|description| {
            (
                tr(Label::FailedToOpenImageTitle, lang).to_owned(),
                description,
            )
        })
    }
}
