//! Local hotkey recording/clearing controls and their shared selection handles.
//!
//! This module does not register global hotkeys or apply settings. Embedding
//! windows read selections and supply display resolution, fonts and messages;
//! keep handle access and event dispatch on the UI thread.
//! The supplied appearance reader preserves live colors without retaining the
//! window or publishing preferences. Recording and selection share only the handle.

use super::*;

#[derive(Clone)]
pub(in crate::windows) struct HotkeyButtonHandle(
    std::rc::Rc<std::cell::RefCell<HotkeyButtonState>>,
);

impl HotkeyButtonHandle {
    pub(super) fn new(value: Option<Hotkey>, resolver: Option<HotkeyDisplayResolver>) -> Self {
        Self(std::rc::Rc::new(std::cell::RefCell::new(
            HotkeyButtonState {
                value,
                recording: false,
                resolver,
            },
        )))
    }

    pub(super) fn value(&self) -> Option<Hotkey> {
        self.0.borrow().value
    }

    pub(super) fn set_value(&self, value: Option<Hotkey>) -> bool {
        let mut state = self.0.borrow_mut();
        if state.value == value {
            return false;
        }
        state.value = value;
        true
    }

    pub(super) fn recording(&self) -> bool {
        self.0.borrow().recording
    }

    pub(super) fn set_recording(&self, recording: bool) -> bool {
        let mut state = self.0.borrow_mut();
        if state.recording == recording {
            return false;
        }
        state.recording = recording;
        true
    }
}

struct HotkeyButtonState {
    value: Option<Hotkey>,
    recording: bool,
    resolver: Option<HotkeyDisplayResolver>,
}

pub(super) struct HotkeyButtonWidget {
    handle: HotkeyButtonHandle,
    rect: Rect,
    cursor_position: Point,
    modifiers: ModifiersState,
    appearance: AppearanceHandle,
}

impl HotkeyButtonWidget {
    const RECORDING_DOT_DIAMETER: f32 = 14.0;
    const RECORDING_COLOR: Color = Color::from_rgb(255, 0, 0);

    pub(super) fn new(handle: HotkeyButtonHandle, appearance: AppearanceHandle) -> Self {
        Self {
            handle,
            rect: Rect::new_empty(),
            cursor_position: Point::new(0.0, 0.0),
            modifiers: ModifiersState::default(),
            appearance,
        }
    }

    fn button_label(&self) -> String {
        let state = self.handle.0.borrow();
        match (state.value, state.recording) {
            (Some(hotkey), _) => state
                .resolver
                .as_ref()
                .map(|resolver| resolver.resolve(hotkey))
                .unwrap_or_else(|| hotkey.to_string()),
            (None, true) => String::new(),
            (None, false) => String::new(),
        }
    }

    fn shows_recording_dot(&self) -> bool {
        let state = self.handle.0.borrow();
        state.value.is_none() && state.recording
    }

    fn contains(&self, point: Point) -> bool {
        rect_contains(self.rect, point)
    }

    fn button_style(&self) -> livesplit_gui::widgets::ButtonStyle {
        // Measurement and painting already observe the live button palette.
        // Retaining a reader preserves that boundary without rebuilding rows.
        let mut style = self.appearance.get().dialog_button_style();
        style.min_width = 132.0;
        style.min_height = 22.0;
        style.font_size = 16.0;
        style.padding_y = 0.0;
        if self.handle.recording() {
            style.colors.text = Self::RECORDING_COLOR;
        }
        style
    }
}

impl<Message> Widget<Message> for HotkeyButtonWidget {
    fn handle_event(&mut self, event: WidgetEvent<'_>) -> WidgetUpdate<Message> {
        match event {
            WidgetEvent::Focused(false) => {
                WidgetUpdate::redraw_if(self.handle.set_recording(false))
            }
            WidgetEvent::ModifiersChanged(modifiers) => {
                self.modifiers = modifiers;
                WidgetUpdate::none()
            }
            WidgetEvent::CursorMoved { position, .. }
            | WidgetEvent::PointerPosition { position } => {
                // Pointer coordinates are needed for clicks, but only entering
                // or leaving the hover state changes the pixels. Repainting on
                // every move redraws the whole scroll panel at mouse poll rate.
                let was_hovered = self.contains(self.cursor_position);
                self.cursor_position = position;
                WidgetUpdate::redraw_if(was_hovered != self.contains(position))
            }
            WidgetEvent::CursorLeft => {
                let was_hovered = self.contains(self.cursor_position);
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

                if self.handle.recording() {
                    return WidgetUpdate::redraw_if(
                        !self.contains(self.cursor_position) && self.handle.set_recording(false),
                    );
                }

                if self.contains(self.cursor_position) {
                    return WidgetUpdate::redraw_if(self.handle.set_recording(true));
                }

                WidgetUpdate::none()
            }
            WidgetEvent::KeyboardInput(event) => {
                if !self.handle.recording() {
                    return WidgetUpdate::none();
                }

                if matches!(event.logical_key, Key::Named(NamedKey::Escape))
                    && event.state == ElementState::Pressed
                    && !event.repeat
                {
                    return WidgetUpdate::redraw_if(self.handle.set_recording(false));
                }

                WidgetUpdate::redraw_if(
                    hotkey_from_key_event(event, self.modifiers)
                        .is_some_and(|hotkey| self.handle.set_value(Some(hotkey))),
                )
            }
            _ => WidgetUpdate::none(),
        }
    }

    fn has_focus(&self) -> bool {
        self.handle.recording()
    }

    fn clear_focus(&mut self) -> bool {
        self.handle.set_recording(false)
    }

    fn measure(&mut self, fonts: &FontContext, available_width: f32) -> GuiResult<WidgetMeasure> {
        let style = self.button_style();
        let label = self.button_label();
        let button = measure_button(fonts, &style, &label);
        Ok(WidgetMeasure {
            width: button.width.min(available_width.max(button.width)),
            height: button.height,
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
        let style = self.button_style();
        let button_state = ButtonVisualState {
            hovered: self.contains(self.cursor_position),
            pressed: false,
        };
        let label = self.button_label();
        draw_button(
            canvas,
            fonts,
            &style,
            ButtonProps {
                label: &label,
                rect: self.rect,
                state: button_state,
                enabled: true,
                focused: false,
            },
        );

        if self.shows_recording_dot() {
            draw_recording_dot(canvas, self.rect);
        }

        Ok(())
    }

    fn cursor_icon(&self) -> CursorIcon {
        if self.contains(self.cursor_position) {
            CursorIcon::Pointer
        } else {
            CursorIcon::Default
        }
    }
}

pub(super) struct HotkeyClearWidget {
    handle: HotkeyButtonHandle,
    rect: Rect,
    cursor_position: Point,
    appearance: AppearanceHandle,
}

impl HotkeyClearWidget {
    const CLEAR_WIDTH: f32 = 20.0;

    pub(super) fn new(handle: HotkeyButtonHandle, appearance: AppearanceHandle) -> Self {
        Self {
            handle,
            rect: Rect::new_empty(),
            cursor_position: Point::new(-1.0, -1.0),
            appearance,
        }
    }

    fn visible(&self) -> bool {
        self.handle.value().is_some()
    }

    fn contains(&self, point: Point) -> bool {
        self.visible() && rect_contains(self.rect, point)
    }
}

impl<Message> Widget<Message> for HotkeyClearWidget {
    fn handle_event(&mut self, event: WidgetEvent<'_>) -> WidgetUpdate<Message> {
        match event {
            WidgetEvent::CursorMoved { position, .. }
            | WidgetEvent::PointerPosition { position } => {
                let was_hovered = self.contains(self.cursor_position);
                self.cursor_position = position;
                WidgetUpdate::redraw_if(was_hovered != self.contains(position))
            }
            WidgetEvent::CursorLeft => {
                let changed = self.visible() && self.contains(self.cursor_position);
                self.cursor_position = Point::new(-1.0, -1.0);
                WidgetUpdate::redraw_if(changed)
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
                if !self.contains(self.cursor_position) {
                    return WidgetUpdate::none();
                }
                let cleared = self.handle.set_value(None);
                let stopped_recording = self.handle.set_recording(false);
                WidgetUpdate::redraw_if(cleared || stopped_recording)
            }
            _ => WidgetUpdate::none(),
        }
    }

    fn measure(&mut self, _fonts: &FontContext, _available_width: f32) -> GuiResult<WidgetMeasure> {
        Ok(WidgetMeasure {
            width: Self::CLEAR_WIDTH,
            height: Self::CLEAR_WIDTH,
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
        if self.visible() {
            draw_hotkey_clear_icon(
                canvas,
                fonts,
                self.rect,
                self.contains(self.cursor_position),
                self.appearance.get(),
            );
        }
        Ok(())
    }

    fn cursor_icon(&self) -> CursorIcon {
        if self.contains(self.cursor_position) {
            CursorIcon::Pointer
        } else {
            CursorIcon::Default
        }
    }
}

fn draw_recording_dot(canvas: &Canvas, rect: Rect) {
    let mut paint = Paint::default();
    paint.set_anti_alias(true);
    paint.set_color(HotkeyButtonWidget::RECORDING_COLOR);
    paint.set_style(livesplit_gui::skia_safe::paint::Style::Fill);
    canvas.draw_circle(
        (rect.center_x(), rect.center_y()),
        HotkeyButtonWidget::RECORDING_DOT_DIAMETER * 0.5,
        &paint,
    );
}

fn draw_hotkey_clear_icon(
    canvas: &Canvas,
    fonts: &FontContext,
    rect: Rect,
    hovered: bool,
    appearance: Appearance,
) {
    let mut icon = IconWidget::from_definition(&TRASH_ICON)
        .expect("trash icon definition should be valid")
        .with_style(IconStyle {
            size: rect.width().min(rect.height()),
            color: if hovered {
                appearance.text_color()
            } else {
                appearance.muted_text_color()
            },
            stroke_width: 2.5,
            // Scale the stroke with the icon when the available space shrinks.
            absolute_stroke_width: false,
        });
    let _ = <IconWidget as Widget<()>>::layout(&mut icon, fonts, rect);
    let _ = <IconWidget as Widget<()>>::draw(&mut icon, canvas, fonts, false);
}

fn rect_contains(rect: Rect, point: Point) -> bool {
    point.x >= rect.left && point.x <= rect.right && point.y >= rect.top && point.y <= rect.bottom
}
