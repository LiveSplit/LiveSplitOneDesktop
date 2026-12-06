//! Retained fill, image and adjustments for a layout background. The editor
//! owns browsing. Publish selected bytes into the core image cache only when
//! extracting the image variant; switching to a color keeps the image draft.

use crate::ui::settings_table::{
    ImageSelectButtonHandle,
    fills::gradient::{Family, Fill, GradientControls},
};
use livesplit_core::settings::{
    BackgroundImage as SettingsBackgroundImage, Gradient as SettingsGradient, ImageCache, ImageId,
    LayoutBackground as SettingsLayoutBackground, Value,
};
use livesplit_gui::widgets::{PanelReturn, PercentageHandle};

pub struct LayoutBackgroundBinding {
    pub colors: GradientControls,
    pub return_to: PanelReturn,
    pub image: ImageSelectButtonHandle,
    /// Brightness, opacity and blur keep their serialized precision until edited.
    pub percentages: [PercentageHandle; 3],
}

impl LayoutBackgroundBinding {
    pub fn new(value: SettingsLayoutBackground<ImageId>) -> Self {
        let (gradient, image) = match value {
            SettingsLayoutBackground::Image(image) => (SettingsGradient::Transparent, Some(image)),
            SettingsLayoutBackground::Gradient(gradient) => (gradient, None),
        };
        let colors = GradientControls::from_gradient(Family::Background, gradient);
        if image.is_some() {
            colors.select(Fill::Image);
        }
        let adjustments = image.map_or([1.0, 1.0, 0.0], |i| [i.brightness, i.opacity, i.blur]);
        Self {
            colors,
            return_to: PanelReturn::default(),
            image: ImageSelectButtonHandle::new(image.map(|i| i.image).unwrap_or_default()),
            percentages: adjustments.map(PercentageHandle::new),
        }
    }

    /// A file can arrive directly on the swatch while it still shows a
    /// gradient. Keep the existing adjustments when activating the image.
    pub fn select_image(&self, bytes: Vec<u8>) -> bool {
        let changed = self.image.select_image_bytes(bytes);
        if self.colors.kind() == Fill::Image {
            return changed;
        }
        self.colors.select(Fill::Image);
        true
    }

    pub fn current_value(
        &self,
        current: &Value,
        image_cache: Option<&mut ImageCache>,
    ) -> Option<Value> {
        let Value::LayoutBackground(current) = current else {
            return None;
        };
        let next = if self.colors.kind() == Fill::Image {
            if let (Some(cache), Some(image)) = (image_cache, self.image.selected_image()) {
                cache.cache(image.id(), || image.clone());
            }
            let [brightness, opacity, blur] =
                self.percentages.each_ref().map(PercentageHandle::fraction);
            SettingsLayoutBackground::Image(SettingsBackgroundImage {
                image: self.image.image_id(),
                brightness,
                opacity,
                blur,
            })
        } else {
            SettingsLayoutBackground::Gradient(self.colors.gradient()?)
        };
        (next != *current).then_some(Value::LayoutBackground(next))
    }
}
