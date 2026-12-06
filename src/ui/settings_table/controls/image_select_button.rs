//! Image-selection state shared by the background editor and its file chooser.
//!
//! The application owns the native chooser. Its result names the row by
//! setting index because a theme change can replace the controls while the
//! chooser is open. Both the row and its popup borrow the same UI-thread
//! image model; file selection is the only operation that supplies new bytes.

use crate::{
    localization::{Label, resolve},
    ui::image_chooser as file_dialog,
};
use livesplit_core::{
    Lang,
    settings::{Image as SettingsImage, ImageId},
};
use livesplit_gui::file_chooser::FileChooser;
use std::{cell::RefCell, rc::Rc};

/// A row's image, shared between its button and the window that applies it.
/// Handles are equal if they are the same row's.
#[derive(Clone)]
pub struct ImageSelectButtonHandle(Rc<RefCell<ImageSelectButtonState>>);

impl PartialEq for ImageSelectButtonHandle {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for ImageSelectButtonHandle {}

impl ImageSelectButtonHandle {
    pub fn new(image_id: ImageId) -> Self {
        Self(Rc::new(RefCell::new(ImageSelectButtonState {
            image_id,
            selected_image: None,
        })))
    }

    pub fn image_id(&self) -> ImageId {
        let state = self.0.borrow();
        state
            .selected_image
            .as_ref()
            .map(|image| *image.id())
            .unwrap_or(state.image_id)
    }

    pub fn selected_image(&self) -> Option<SettingsImage> {
        self.0.borrow().selected_image.clone()
    }

    /// Select an image file's bytes, which the settings decode later. Returns
    /// whether the selection changed.
    pub fn select_image_bytes(&self, bytes: Vec<u8>) -> bool {
        self.set_selected_image(SettingsImage::new(bytes.into(), SettingsImage::LARGE))
    }

    fn set_selected_image(&self, image: SettingsImage) -> bool {
        let mut state = self.0.borrow_mut();
        let next_id = *image.id();

        if state.image_id == next_id && state.selected_image.is_none() {
            return false;
        }

        state.image_id = next_id;
        state.selected_image = Some(image);
        true
    }
}

struct ImageSelectButtonState {
    image_id: ImageId,
    selected_image: Option<SettingsImage>,
}

/// The chooser for a settings row's image.
pub fn background_image_chooser(lang: Lang) -> FileChooser {
    file_dialog::image_chooser(resolve(Label::ChooseBackgroundImageTitle, lang), lang)
}

#[cfg(test)]
mod tests {
    //! Explicit row-language and selected-image transport checks. No chooser,
    //! image decoding, desktop resources or global preference changes are used.

    use crate::ui::settings_table::controls::image_select_button::*;
    use livesplit_core::settings::{
        BackgroundImage as SettingsBackgroundImage, Image as SettingsImage, ImageCache, ImageId,
        LayoutBackground as SettingsLayoutBackground, Value,
    };

    #[test]
    fn selecting_encoded_bytes_preserves_their_image_identity() {
        let handle = ImageSelectButtonHandle::new(ImageId::default());
        let bytes = b"fixture.image".to_vec();
        let image = SettingsImage::new(bytes.clone().into(), SettingsImage::LARGE);
        assert!(handle.selected_image().is_none());
        assert!(handle.select_image_bytes(bytes));
        assert_eq!(handle.image_id(), *image.id());
        assert_eq!(
            handle.selected_image().as_ref().map(|image| *image.id()),
            Some(*image.id())
        );
    }

    #[test]
    fn background_extraction_publishes_the_selected_image_with_its_identity() {
        use crate::ui::settings_table::fills::layout_background::LayoutBackgroundBinding;

        let current = Value::LayoutBackground(SettingsLayoutBackground::Image(
            SettingsBackgroundImage::default(),
        ));

        let control = LayoutBackgroundBinding::new(SettingsLayoutBackground::Image(
            SettingsBackgroundImage::default(),
        ));

        // Selection transport needs an identity, not image decoding or a chooser.
        let image = SettingsImage::new(b"fixture.background".to_vec().into(), SettingsImage::LARGE);
        control.image.set_selected_image(image.clone());
        let mut cache = ImageCache::new();

        assert!(
            control
                .current_value(&Value::Bool(false), Some(&mut cache))
                .is_none()
        );

        assert!(cache.lookup(image.id()).is_none());
        assert!(matches!(
            control.current_value(&current, Some(&mut cache)),
            Some(Value::LayoutBackground(SettingsLayoutBackground::Image(selected)))
                if selected.image == *image.id()
        ));
        assert!(cache.lookup(image.id()).is_some());
        assert_eq!(control.image.image_id(), *image.id());
        assert!(control.image.selected_image().is_some());
    }
}
