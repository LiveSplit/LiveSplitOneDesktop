//! Retained background controls and their conversion back into layout settings.
//! The row supplies the language and owns popup and file chooser presentation.

use crate::windows::settings_table::{
    ImageCache, ImageId, ImageSelectButtonHandle, Lang, SettingsLayoutBackground, Value,
    background::{
        LayoutBackgroundControlValues, LayoutBackgroundSettingKind,
        layout_background_color_handles, layout_background_image_id,
        layout_background_value_from_controls,
    },
    gradient::GradientControls,
};
use livesplit_gui::widgets::PercentageHandle;

pub struct LayoutBackgroundBinding {
    pub colors: GradientControls,
    pub image: ImageSelectButtonHandle,
    /// Brightness, opacity and blur keep their serialized precision until edited.
    pub percentages: [PercentageHandle; 3],
}

impl LayoutBackgroundBinding {
    pub fn new(value: SettingsLayoutBackground<ImageId>, lang: Lang) -> Self {
        let percentages = match value {
            SettingsLayoutBackground::Image(image) => [image.brightness, image.opacity, image.blur],
            SettingsLayoutBackground::Gradient(_) => [1.0, 1.0, 0.0],
        };
        Self {
            colors: GradientControls::new(
                LayoutBackgroundSettingKind::labels(lang),
                LayoutBackgroundSettingKind::from_background(value).index(),
                layout_background_color_handles(value),
            ),
            image: ImageSelectButtonHandle::new(layout_background_image_id(value)),
            percentages: percentages.map(PercentageHandle::new),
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
            percentages: self.percentages.each_ref().map(PercentageHandle::fraction),
            image_cache,
        })?;
        (next != *current).then_some(Value::LayoutBackground(next))
    }
}
