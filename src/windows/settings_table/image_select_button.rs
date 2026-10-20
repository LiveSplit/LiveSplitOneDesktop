//! Image-selection button state, selected-image transport and widget presentation.
//!
//! Embedding windows receive value/error messages and apply settings. Shared
//! handles and button callbacks stay on the UI thread with caller-supplied fonts
//! and resolved language. Embedding windows rebuild row configuration on language
//! changes; this widget never chooses a language or observes global preferences.
//! Its caller's appearance reader supplies live button styles at the existing
//! measure/draw boundary; selection/error transport does not depend on appearance.

use crate::{
    localization::{Label, resolve},
    windows::settings_table::*,
};
use livesplit_gui::widgets::ButtonStyle;
use rfd::FileDialog;
use std::{cell::RefCell, fs, rc::Rc};

#[derive(Clone)]
pub struct ImageSelectButtonHandle(Rc<RefCell<ImageSelectButtonState>>);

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

pub struct ImageSelectButtonWidget<Message> {
    messages: SettingsPanelMessages<Message>,
    handle: ImageSelectButtonHandle,
    rect: Rect,
    cursor_position: Point,
    lang: Lang,
    appearance: AppearanceHandle,
}

impl<Message: Clone> ImageSelectButtonWidget<Message> {
    pub fn new(
        handle: ImageSelectButtonHandle,
        lang: Lang,
        appearance: AppearanceHandle,
        messages: SettingsPanelMessages<Message>,
    ) -> Self {
        Self {
            messages,
            handle,
            rect: Rect::new_empty(),
            cursor_position: Point::new(-1.0, -1.0),
            lang,
            appearance,
        }
    }

    fn apply_selection_result(
        &mut self,
        result: Result<Option<SettingsImage>, String>,
    ) -> WidgetUpdate<Message> {
        // Both success and failure leave with this event. The shared image model
        // retains the editable value only; it cannot replay a previous error.
        match result {
            Ok(Some(image)) => {
                if self.handle.set_selected_image(image) {
                    WidgetUpdate::redraw_with(self.messages.apply.clone())
                } else {
                    WidgetUpdate::none()
                }
            }
            Ok(None) => WidgetUpdate::none(),
            Err(error) => WidgetUpdate::redraw_with((self.messages.image_error)(error)),
        }
    }

    fn style(&self) -> ButtonStyle {
        let mut style = self.appearance.get().dialog_button_style();
        style.min_width = 150.0;
        style.min_height = 22.0;
        style.font_size = 16.0;
        style.padding_y = 0.0;
        style
    }

    fn label(&self) -> &'static str {
        if self.handle.image_id().is_empty() {
            resolve(Label::ChooseImage, self.lang)
        } else {
            resolve(Label::ChangeImage, self.lang)
        }
    }

    fn contains_cursor(&self) -> bool {
        rect_contains(self.rect, self.cursor_position)
    }
}

impl<Message: Clone> Widget<Message> for ImageSelectButtonWidget<Message> {
    fn handle_event(&mut self, event: WidgetEvent<'_>) -> WidgetUpdate<Message> {
        match event {
            WidgetEvent::CursorMoved { position, .. }
            | WidgetEvent::PointerPosition { position } => {
                // Pointer coordinates are needed for clicks, but only entering
                // or leaving the hover state changes the pixels. Repainting on
                // every move redraws the whole scroll panel at mouse poll rate.
                let was_hovered = self.contains_cursor();
                self.cursor_position = position;
                WidgetUpdate::redraw_if(was_hovered != self.contains_cursor())
            }
            WidgetEvent::CursorLeft => {
                let was_hovered = self.contains_cursor();
                self.cursor_position = Point::new(-1.0, -1.0);
                WidgetUpdate::redraw_if(was_hovered)
            }

            WidgetEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                position,
                ..
            } => {
                if let Some(position) = position {
                    self.cursor_position = position;
                }

                if !self.contains_cursor() {
                    return WidgetUpdate::none();
                }

                self.apply_selection_result(choose_background_image(self.lang))
            }
            _ => WidgetUpdate::none(),
        }
    }

    fn measure(&mut self, fonts: &FontContext, available_width: f32) -> GuiResult<WidgetMeasure> {
        let measure = measure_button(fonts, &self.style(), self.label());
        Ok(WidgetMeasure {
            width: measure.width.min(available_width.max(measure.width)),
            height: measure.height,
        })
    }

    fn layout(&mut self, _fonts: &FontContext, rect: Rect) -> GuiResult<()> {
        self.rect = rect;
        Ok(())
    }

    fn draw(
        &mut self,
        canvas: &Canvas,
        fonts: &FontContext,
        _caret_visible: bool,
    ) -> GuiResult<()> {
        draw_button(
            canvas,
            fonts,
            &self.style(),
            ButtonProps {
                label: self.label(),
                rect: self.rect,
                state: ButtonVisualState {
                    hovered: self.contains_cursor(),
                    pressed: false,
                },
                enabled: true,
                focused: false,
            },
        );
        Ok(())
    }

    fn cursor_icon(&self) -> CursorIcon {
        if self.contains_cursor() {
            CursorIcon::Pointer
        } else {
            CursorIcon::Default
        }
    }
}

fn choose_background_image(lang: Lang) -> Result<Option<SettingsImage>, String> {
    let Some(path) = FileDialog::new()
        .set_title(resolve(Label::ChooseBackgroundImageTitle, lang))
        .add_filter(
            resolve(Label::Image, lang),
            &["png", "jpg", "jpeg", "bmp", "gif", "webp", "ico"],
        )
        .pick_file()
    else {
        return Ok(None);
    };

    let bytes = fs::read(&path).map_err(|error| format!("{}: {}", path.display(), error))?;
    Ok(Some(SettingsImage::new(bytes.into(), SettingsImage::LARGE)))
}

fn rect_contains(rect: Rect, point: Point) -> bool {
    point.x >= rect.left && point.x <= rect.right && point.y >= rect.top && point.y <= rect.bottom
}

#[cfg(test)]
mod tests {
    //! Explicit row-language and selected-image transport checks. No chooser,
    //! image decoding, desktop resources or global preference changes are used.

    use crate::{
        localization::SUPPORTED_LANGUAGES, windows::settings_table::image_select_button::*,
    };
    use livesplit_gui::theme::LiveAppearance;

    #[test]
    fn supplied_language_labels_follow_image_state_and_return_selection_actions() {
        for &lang in SUPPORTED_LANGUAGES {
            let handle = ImageSelectButtonHandle::new(ImageId::default());
            let mut widget = ImageSelectButtonWidget::new(
                handle.clone(),
                lang,
                LiveAppearance::new(Appearance::Dark).reader(),
                SettingsPanelMessages::new("fixture.apply".to_owned(), |error| error),
            );
            assert_eq!(widget.label(), resolve(Label::ChooseImage, lang));
            // The model identifies encoded bytes without decoding them. This
            // fixture only exercises selection transport, never image drawing.
            let image = SettingsImage::new(b"fixture.image".to_vec().into(), SettingsImage::LARGE);
            let selected = widget.apply_selection_result(Ok(Some(image.clone())));
            assert!(selected.needs_redraw);
            assert_eq!(selected.message.as_deref(), Some("fixture.apply"));
            assert_eq!(widget.label(), resolve(Label::ChangeImage, lang));
            assert_eq!(handle.image_id(), *image.id());
            assert_eq!(
                handle.selected_image().as_ref().map(|image| *image.id()),
                Some(*image.id())
            );
            assert_eq!(widget.label(), resolve(Label::ChangeImage, lang));
        }
    }

    #[test]
    fn background_extraction_keeps_image_cache_publication_before_validation() {
        use crate::windows::settings_table::layout_background::LayoutBackgroundBinding;

        let current = Value::LayoutBackground(SettingsLayoutBackground::Image(
            SettingsBackgroundImage::default(),
        ));
        let control = LayoutBackgroundBinding::new(
            SettingsLayoutBackground::Image(SettingsBackgroundImage::default()),
            Lang::Japanese,
            Appearance::Dark,
        );
        // Selection transport needs an identity, not image decoding or a chooser.
        let image = SettingsImage::new(b"fixture.background".to_vec().into(), SettingsImage::LARGE);
        control.image.set_selected_image(image.clone());
        control.brightness.with_field_mut(|field| {
            field.input.select_all();
            field.input.insert_text("101");
        });
        let mut cache = ImageCache::new();
        assert!(
            control
                .current_value(&Value::Bool(false), Some(&mut cache))
                .is_none()
        );
        assert!(cache.lookup(image.id()).is_none());
        assert!(control.current_value(&current, Some(&mut cache)).is_none());
        assert!(cache.lookup(image.id()).is_some());
        assert_eq!(control.image.image_id(), *image.id());
        assert!(control.image.selected_image().is_some());
    }

    #[test]
    fn image_errors_return_without_mutating_the_value_or_replaying_on_cancel() {
        for &lang in SUPPORTED_LANGUAGES {
            let handle = ImageSelectButtonHandle::new(ImageId::default());
            let mut widget = ImageSelectButtonWidget::new(
                handle.clone(),
                lang,
                LiveAppearance::new(Appearance::Dark).reader(),
                SettingsPanelMessages::new("fixture.apply".to_owned(), |error| error),
            );
            let failed = widget.apply_selection_result(Err("fixture.error: 診断".into()));
            assert!(failed.needs_redraw);
            assert_eq!(failed.message.as_deref(), Some("fixture.error: 診断"));
            assert!(handle.image_id().is_empty());
            assert!(handle.selected_image().is_none());
            let cancelled = widget.apply_selection_result(Ok(None));
            assert!(!cancelled.needs_redraw && cancelled.message.is_none());
        }
    }
}
