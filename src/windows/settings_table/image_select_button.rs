//! Image-selection button state, selected-image transport and widget presentation.
//!
//! Embedding windows consume selected images/errors and apply settings. Shared
//! handles and button callbacks stay on the UI thread with caller-supplied fonts.

use super::*;
use crate::localization::{Label, resolve_current};

#[derive(Clone)]
pub(in crate::windows) struct ImageSelectButtonHandle(
    std::rc::Rc<std::cell::RefCell<ImageSelectButtonState>>,
);

impl ImageSelectButtonHandle {
    pub(super) fn new(image_id: ImageId) -> Self {
        Self(std::rc::Rc::new(std::cell::RefCell::new(
            ImageSelectButtonState {
                image_id,
                selected_image: None,
                pending_error: None,
            },
        )))
    }

    pub(super) fn image_id(&self) -> ImageId {
        let state = self.0.borrow();
        state
            .selected_image
            .as_ref()
            .map(|image| *image.id())
            .unwrap_or(state.image_id)
    }

    pub(super) fn selected_image(&self) -> Option<SettingsImage> {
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

    fn set_pending_error(&self, error: String) {
        self.0.borrow_mut().pending_error = Some(error);
    }

    pub(super) fn take_pending_error(&self) -> Option<String> {
        self.0.borrow_mut().pending_error.take()
    }
}

struct ImageSelectButtonState {
    image_id: ImageId,
    selected_image: Option<SettingsImage>,
    pending_error: Option<String>,
}

pub(super) struct ImageSelectButtonWidget {
    handle: ImageSelectButtonHandle,
    rect: Rect,
    cursor_position: Point,
}

impl ImageSelectButtonWidget {
    pub(super) fn new(handle: ImageSelectButtonHandle) -> Self {
        Self {
            handle,
            rect: Rect::new_empty(),
            cursor_position: Point::new(-1.0, -1.0),
        }
    }

    fn style(&self) -> livesplit_gui::widgets::ButtonStyle {
        let mut style = compact_editor_footer_button_style();
        style.min_width = 150.0;
        style.min_height = 22.0;
        style.font_size = 16.0;
        style.padding_y = 0.0;
        style
    }

    fn label(&self) -> &'static str {
        if self.handle.image_id().is_empty() {
            resolve_current(Label::ChooseImage)
        } else {
            resolve_current(Label::ChangeImage)
        }
    }

    fn contains_cursor(&self) -> bool {
        rect_contains(self.rect, self.cursor_position)
    }
}

impl<Message> Widget<Message> for ImageSelectButtonWidget {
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

                match choose_background_image() {
                    Ok(Some(image)) => {
                        WidgetUpdate::redraw_if(self.handle.set_selected_image(image))
                    }
                    Ok(None) => WidgetUpdate::none(),
                    Err(error) => {
                        self.handle.set_pending_error(error);
                        WidgetUpdate::redraw()
                    }
                }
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

fn choose_background_image() -> Result<Option<SettingsImage>, String> {
    let Some(path) = rfd::FileDialog::new()
        .set_title(resolve_current(Label::ChooseBackgroundImageTitle))
        .add_filter(
            resolve_current(Label::Image),
            &["png", "jpg", "jpeg", "bmp", "gif", "webp", "ico"],
        )
        .pick_file()
    else {
        return Ok(None);
    };

    let bytes = std::fs::read(&path).map_err(|error| format!("{}: {}", path.display(), error))?;
    Ok(Some(SettingsImage::new(bytes.into(), SettingsImage::LARGE)))
}

fn rect_contains(rect: Rect, point: Point) -> bool {
    point.x >= rect.left && point.x <= rect.right && point.y >= rect.top && point.y <= rect.bottom
}
