//! Inline buttons at a field's trailing edge, such as the password eye. They
//! use the ordinary button interaction state so click cancellation, keyboard
//! activation, and focus behave like other controls: each is a Tab stop after
//! the text. The parent supplies the localized accessible name, owns the
//! editable text and performs the activation the button's kind stands for. It
//! also supplies bounds and all paint through TextInputStyle; the internal
//! button is never measured or drawn as an independent control.

use crate::{
    FontContext, GuiResult,
    graphics::{
        Canvas, Color, Point, Rect,
        drawing::draw_control_outline,
        icons::{EYE_ICON, EYE_OFF_ICON},
    },
    interaction::events::{ElementState, MouseButton},
    text::editor::TextInputStyle,
    widgets::{
        Button, ButtonColors, ButtonData, ButtonStyle, Event, Icon, IconStyle, Update, Widget,
        controls::text_input::{TextInput, TextInputChrome},
    },
};
use std::{mem, ops::ControlFlow, slice};

pub(crate) const BUTTON_WIDTH: f32 = 28.0;

// Only Button's interaction/focus state is used. Empty metrics and clear
// colors describe the absence of independent text/chrome; parent layout and draw
// supply the real geometry and paint. Avoid selecting an unused palette here or
// adding an earlier TextInputChrome::style callback just to configure this child.
const INTERACTION_STYLE: ButtonStyle = ButtonStyle {
    font_size: 0.0,
    padding_x: 0.0,
    padding_y: 0.0,
    border_radius: 0.0,
    border_width: 0.0,
    focused_border_width: 0.0,
    focus_outset: 0.0,
    min_width: 0.0,
    min_height: 0.0,
    font_families: &[],
    colors: ButtonColors {
        fill_top: Color::TRANSPARENT,
        fill_bottom: Color::TRANSPARENT,
        hover_fill_top: Color::TRANSPARENT,
        hover_fill_bottom: Color::TRANSPARENT,
        pressed_fill_top: Color::TRANSPARENT,
        pressed_fill_bottom: Color::TRANSPARENT,
        disabled_fill_top: Color::TRANSPARENT,
        disabled_fill_bottom: Color::TRANSPARENT,
        border: Color::TRANSPARENT,
        focused_border: Color::TRANSPARENT,
        text: Color::TRANSPARENT,
        hover_text: Color::TRANSPARENT,
        pressed_text: Color::TRANSPARENT,
        disabled_text: Color::TRANSPARENT,
    },
};

#[derive(Clone)]
pub(crate) struct Activate;

impl ButtonData for Activate {
    fn label(&self) -> &str {
        // The parent adds the localized accessibility node. This internal
        // action has no visible text because it is rendered as an icon.
        ""
    }
}

/// What a trailing button does, and the icons it draws for it.
pub(crate) enum TrailingButtonKind {
    /// Shows or hides a secret field's text.
    Visibility(Box<EyeIcons>),
    /// Retries the failed work the field reports (see
    /// [`TextInputChrome::status`]). It covers the status slot, where the
    /// field's renderer draws the warning sign; the button adds only its
    /// keyboard focus outline.
    Retry,
}

/// The eye's two states. Boxed: they are far larger than the other kinds.
pub(crate) struct EyeIcons {
    eye: Icon,
    eye_off: Icon,
}

pub(crate) struct TrailingButton {
    pub button: Button<Activate>,
    pub rect: Rect,
    pub pointer_pressed: bool,
    pub kind: TrailingButtonKind,
}

impl TrailingButton {
    pub fn visibility() -> GuiResult<Self> {
        // Parse each icon once per secret field, never on the redraw path.
        Ok(Self::new(TrailingButtonKind::Visibility(Box::new(
            EyeIcons {
                eye: Icon::from_definition(&EYE_ICON)?,
                eye_off: Icon::from_definition(&EYE_OFF_ICON)?,
            },
        ))))
    }

    pub fn retry() -> Self {
        Self::new(TrailingButtonKind::Retry)
    }

    fn new(kind: TrailingButtonKind) -> Self {
        Self {
            button: Button::with_style(Activate, INTERACTION_STYLE),
            rect: Rect::new_empty(),
            pointer_pressed: false,
            kind,
        }
    }

    pub fn draw(
        &mut self,
        canvas: &Canvas,
        fonts: &FontContext,
        rect: Rect,
        style: &TextInputStyle,
        visible: bool,
        pointer_position: Point,
    ) -> GuiResult<()> {
        self.rect = rect;
        self.button.layout(fonts, rect)?;
        // The toggle may have just been created or moved by layout underneath
        // an idle pointer. Refresh hover using its final geometry before paint.
        self.button.handle_event(Event::PointerPosition {
            position: pointer_position,
        });

        // Keep inline chrome clear of the textbox's focus border. Hover changes
        // only icon opacity; keyboard focus still needs a visible outline.
        let focused = self.button.has_focus() && !self.pointer_pressed;

        if focused {
            draw_control_outline(
                canvas,
                rect,
                style.border_radius,
                style.focused_border_width,
                style.colors.focused_border,
            );
        }

        let color = if self.button.visual_state().hovered
            || focused
            || style.colors.selected_text.is_some()
        {
            style.colors.text
        } else {
            style
                .colors
                .text
                .with_a((f32::from(style.colors.text.a()) * 0.65).round() as u8)
        };

        // Match the web control's 16 px Lucide icons. Icon preserves the
        // original stroke width relative to the 24-unit view box.
        let side = 16.0_f32.min(rect.width()).min(rect.height()).max(0.0);
        let icon = match &mut self.kind {
            TrailingButtonKind::Visibility(icons) => {
                if visible {
                    &mut icons.eye_off
                } else {
                    &mut icons.eye
                }
            }
            TrailingButtonKind::Retry => return Ok(()),
        };

        icon.set_style(IconStyle {
            size: side,
            color,
            ..IconStyle::default()
        });
        <Icon as Widget>::layout(
            icon,
            fonts,
            Rect::from_xywh(
                rect.center_x() - side * 0.5,
                rect.center_y() - side * 0.5,
                side,
                side,
            ),
        )?;
        <Icon as Widget>::draw(icon, canvas, fonts, false)
    }
}

impl<T: TextInputChrome> TextInput<T> {
    /// Let the trailing button consume activation before editing sees it.
    /// Unconsumed hover/focus paint is merged only by the ordinary edit path.
    pub(crate) fn handle_trailing_button_event<Message>(
        &mut self,
        event: &Event<'_>,
    ) -> ControlFlow<Update<Message>, bool> {
        let mut visibility_redraw = false;

        if let Some(toggle) = self.trailing_button.as_mut() {
            let button_focused = toggle.button.has_focus();

            let consume = match event {
                Event::Focused(false) | Event::WindowFocused(false) => {
                    // Losing pointer ownership cancels the outstanding release
                    // even when native deactivation retains the text target.
                    toggle.pointer_pressed = false;
                    false
                }
                Event::MouseInput {
                    state,
                    button: MouseButton::Left,
                    position,
                    ..
                } => {
                    let hit = position.is_some_and(|position| toggle.rect.contains(position));

                    if *state == ElementState::Pressed {
                        toggle.pointer_pressed = hit;
                        hit
                    } else {
                        mem::take(&mut toggle.pointer_pressed)
                    }
                }

                Event::KeyboardInput(_)
                | Event::Edit { .. }
                | Event::ContextMenu { .. }
                | Event::Ime(_) => button_focused,
                _ => false,
            };

            let button_update = if matches!(
                event,
                Event::MouseInput { button, .. } if *button != MouseButton::Left
            ) {
                Update::none()
            } else {
                toggle.button.handle_event((*event).clone())
            };
            visibility_redraw = button_update.needs_redraw;

            if consume {
                if let Event::MouseInput { state, .. } = event {
                    // Pointer activation keeps typing in the input, matching
                    // inline editor controls without moving the caret to the
                    // end of the value or discarding its current selection.
                    // Clearing the button on press would also cancel its
                    // pressed state, preventing the release from clicking.
                    if *state == ElementState::Released {
                        toggle.button.clear_focus();
                    }

                    self.model.with_field_mut(|field| {
                        self.controller
                            .set_focused_field(slice::from_mut(field), Some(0));
                    });
                }

                if button_update.message.is_some() {
                    self.activate_trailing_button();
                }

                // The field consumes the private action here. Keep the button's
                // key ownership so activating it cannot also page a parent.
                return ControlFlow::Break(Update {
                    needs_redraw: true,
                    ..button_update.replace_message(None)
                });
            }
        }

        ControlFlow::Continue(visibility_redraw)
    }
}

#[cfg(test)]
mod tests {
    //! CPU comparison with the themed button payload. The parent owns
    //! geometry and paint; these fixtures create no window or global publisher.

    use crate::{
        FrameRequest,
        appearance::theme::{Appearance, FONT_SIZE_CONTROL},
        graphics::{surfaces, text::FontMgr},
        widgets::controls::text_input::chrome::trailing_button::*,
    };

    // Fractional logical-pixel bounds expose outline and icon placement while
    // keeping both constructors on the same small CPU viewport.
    const WIDTH: i32 = 96;
    const HEIGHT: i32 = 64;

    fn bounds() -> Rect {
        Rect::from_xywh(6.5, 9.25, 25.5, 37.5)
    }

    fn paint(
        toggle: &mut TrailingButton,
        fonts: &FontContext,
        style: &TextInputStyle,
        visible: bool,
        pointer: Point,
    ) -> Vec<u8> {
        let mut surface = surfaces::raster_n32_premul((WIDTH, HEIGHT))
            .expect("the bounded eye-control CPU surface allocates");
        surface.canvas().clear(Color::TRANSPARENT);
        toggle
            .draw(surface.canvas(), fonts, bounds(), style, visible, pointer)
            .expect("the compiled eye icons draw on CPU");
        surface
            .peek_pixels()
            .expect("a raster surface exposes pixels")
            .bytes()
            .expect("the raster pixels have backing storage")
            .to_vec()
    }

    #[test]
    fn internal_button_style_does_not_affect_eye_paint_geometry_or_focus() {
        let fonts = FontContext::new(FontMgr::new());
        let inside = bounds().center();
        let outside = Point::new(WIDTH as f32, HEIGHT as f32);

        for appearance in [Appearance::Dark, Appearance::Light] {
            let mut input_style = appearance.text_input_style(FONT_SIZE_CONTROL);
            // The outline must come from the input, including custom metrics.
            input_style.border_radius = 7.25;
            input_style.focused_border_width = 2.5;

            for button_appearance in [Appearance::Dark, Appearance::Light] {
                let mut actual =
                    TrailingButton::visibility().expect("eye icon definitions are valid");
                let mut reference =
                    TrailingButton::visibility().expect("eye icon definitions are valid");
                reference.button = Button::with_style(Activate, button_appearance.button_style());

                for visible in [false, true] {
                    for (focused, pressed, pointer) in [
                        (false, false, outside),
                        (false, false, inside),
                        (true, false, outside),
                        (true, true, inside),
                    ] {
                        for toggle in [&mut actual, &mut reference] {
                            if focused {
                                toggle.button.focus_first();
                            } else {
                                toggle.button.clear_focus();
                            }

                            toggle.pointer_pressed = pressed;
                        }

                        let pixels = paint(&mut actual, &fonts, &input_style, visible, pointer);
                        assert!(
                            pixels == paint(&mut reference, &fonts, &input_style, visible, pointer)
                        );
                        assert_eq!(actual.rect, bounds());

                        assert_eq!(
                            actual.button.focused_rect(),
                            reference.button.focused_rect()
                        );

                        assert_eq!(actual.button.has_focus(), focused);

                        assert_eq!(
                            actual.button.visual_state().hovered,
                            reference.button.visual_state().hovered
                        );

                        assert_eq!(actual.button.frame_request(), FrameRequest::default());
                    }
                }

                let hidden = paint(&mut actual, &fonts, &input_style, false, inside);
                let revealed = paint(&mut actual, &fonts, &input_style, true, inside);
                assert!(hidden != revealed, "both original eye icons remain visible");
            }
        }
    }
}
