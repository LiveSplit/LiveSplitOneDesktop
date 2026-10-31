//! Retained color-picker text form and text-controller integration.
//!
//! Owns the controller, field drafts and hit/IME layouts on the UI thread. Native
//! menu publication and color effects belong to the popup; an edit returns an
//! explicit proposal so publication can still precede synchronization. Construction
//! keeps field creation before clipboard/controller setup. Geometry must match the
//! current mode; drawing reuses layout storage without copying validity or bounds.

use crate::{
    ClickSettings, EditingContext, FontContext, ImeCursorArea,
    color_model::ColorValue,
    popup_runtime::color_picker::{
        geometry::ColorPickerGeometry,
        input_model::{ColorInputFields, ColorPickerMode},
    },
    text_input::{
        EditCommand, KillBuffer, SelectionAppearance, TextInputColors, TextInputContextMenuAction,
        TextInputContextMenuState, TextInputController, TextInputLayout, TextInputProps,
        TextInputSingleLineAlign, TextInputStyle, draw_text_input,
    },
    theme::{Appearance, FONT_FAMILIES, FONT_SIZE_BODY, FONT_SIZE_HIDDEN},
    widgets::ColorPickerStyle,
};
use skia_safe::{Canvas, Color, Point, Size};
use winit::{
    event::{ElementState, Ime, KeyEvent, MouseButton},
    keyboard::ModifiersState,
};

// The pinned Windows clipboard constructor needs no native service. Linux/macOS
// controller construction does, so pure field-model tests cover those platforms.
#[cfg(all(test, target_os = "windows"))]
mod tests;

#[cfg(test)]
mod edit_tests;

pub(crate) enum ColorInputEdit {
    Unfocused,
    Invalid,
    Color(ColorValue),
}

pub(crate) struct ColorPickerInputs {
    // The controller/clipboard still releases before retained field and paragraph
    // resources. Field validity now lives with its channel, not a parallel vector.
    controller: TextInputController,
    fields: ColorInputFields,
    layouts: Vec<TextInputLayout>,
}

impl ColorPickerInputs {
    pub(crate) fn new(mode: ColorPickerMode, color: ColorValue) -> Self {
        let mut fields = ColorInputFields::new(mode, color);
        let mut controller = TextInputController::new();
        controller.set_focused_field(fields.fields_mut(), None);
        Self {
            controller,
            fields,
            layouts: Vec::new(),
        }
    }

    pub(crate) fn mode(&self) -> ColorPickerMode {
        self.fields.mode()
    }

    pub(crate) fn next_mode(&mut self, color: ColorValue) {
        self.fields = ColorInputFields::new(self.mode().next(), color);
        self.layouts.clear();
        self.controller
            .set_focused_field(self.fields.fields_mut(), None);
    }

    pub(crate) fn synchronize(&mut self, color: ColorValue, preserve_focused: bool) -> bool {
        let focused = if preserve_focused {
            self.controller.focused_field()
        } else {
            None
        };

        self.fields.synchronize(color, focused)
    }

    pub(crate) fn edited_color(&mut self, color: ColorValue) -> ColorInputEdit {
        let Some(index) = self.controller.focused_field() else {
            return ColorInputEdit::Unfocused;
        };

        match self.fields.parsed_edit(index, color) {
            Some(color) => ColorInputEdit::Color(color),
            None => ColorInputEdit::Invalid,
        }
    }

    pub(crate) fn blur(&mut self, preserve_selection: bool) -> bool {
        self.controller
            .blur(self.fields.fields_mut(), !preserve_selection)
    }

    pub(crate) fn apply_context_menu_action(&mut self, action: TextInputContextMenuAction) -> bool {
        self.controller
            .apply_context_menu_action(self.fields.fields_mut(), action)
    }

    pub(crate) fn prepare_context_menu(
        &mut self,
        position: Point,
    ) -> Option<TextInputContextMenuState> {
        self.controller
            .prepare_context_menu(self.fields.fields_mut(), &self.layouts, position)
    }

    pub(crate) fn contains(&self, position: Point) -> bool {
        self.layouts.iter().any(|layout| layout.contains(position))
    }

    pub(crate) fn context_menu_requested(&self, event: &KeyEvent) -> bool {
        self.controller.context_menu_requested(event)
    }

    pub(crate) fn focused_context_menu(&mut self) -> Option<(usize, TextInputContextMenuState)> {
        let index = self.controller.focused_field()?;
        let state = self
            .controller
            .focused_context_menu_state(self.fields.fields())?;
        Some((index, state))
    }

    pub(crate) fn handle_cursor_moved(&mut self, position: Point) -> bool {
        self.controller
            .handle_cursor_moved(self.fields.fields_mut(), &self.layouts, position)
    }

    pub(crate) fn handle_mouse_input(
        &mut self,
        state: ElementState,
        button: MouseButton,
        click_settings: ClickSettings,
    ) -> bool {
        self.controller.handle_mouse_input(
            self.fields.fields_mut(),
            &self.layouts,
            state,
            button,
            click_settings,
        )
    }

    pub(crate) fn handle_modifiers_changed(&mut self, modifiers: ModifiersState) {
        self.controller.handle_modifiers_changed(modifiers);
    }

    pub(crate) fn handle_keyboard_input(&mut self, event: &KeyEvent) -> bool {
        self.controller
            .handle_keyboard_input(self.fields.fields_mut(), &self.layouts, event)
    }

    pub(crate) fn handle_edit_command(
        &mut self,
        command: EditCommand,
        kill_buffer: &KillBuffer,
    ) -> bool {
        self.controller.set_kill_buffer(kill_buffer.clone());
        self.controller
            .apply_edit_command(self.fields.fields_mut(), &self.layouts, command)
    }

    /// An IME composition gets the first Escape before popup dismissal. Ordinary
    /// field focus alone must not consume an extra dismissal keypress.
    pub(crate) fn has_active_preedit(&self) -> bool {
        self.controller
            .focused_field()
            .and_then(|index| self.fields.fields().get(index))
            .is_some_and(|field| field.input.has_active_preedit())
    }

    pub(crate) fn handle_ime(&mut self, event: Ime) -> bool {
        self.controller
            .handle_ime_event(self.fields.fields_mut(), event)
    }

    pub(crate) fn ime_allowed(&self) -> bool {
        self.controller.ime_allowed()
    }

    pub(crate) fn editing(&self) -> Option<EditingContext> {
        self.controller.editing(self.fields.fields())
    }

    pub(crate) fn ime_cursor_area(&self) -> Option<ImeCursorArea> {
        self.controller
            .ime_cursor_area(self.fields.fields(), &self.layouts)
    }

    pub(crate) fn draw(
        &mut self,
        canvas: &Canvas,
        fonts: &FontContext,
        geometry: &ColorPickerGeometry<'_>,
        size: Size,
        appearance: Appearance,
        caret_visible: bool,
    ) {
        let focused = self.controller.focused_field();
        // Only two or four fields exist. Clearing keeps bounded layout capacity;
        // plain field data invokes no callbacks while the new layouts are built.
        self.layouts.clear();

        for (index, field) in self.fields.fields_mut().iter_mut().enumerate() {
            let style =
                color_picker_text_input_style(geometry.style, field.data.invalid(), appearance);

            let layout = draw_text_input(
                canvas,
                fonts,
                &mut field.input,
                &style,
                TextInputProps {
                    label: "",
                    placeholder: "",
                    inline_preview: None,
                    trailing_text: field.data.unit(),
                    spin_buttons: None,
                    suggestion_button: false,
                    trailing_button_width: 0.0,
                    outer_rect: geometry.input_rect(index, size.width, size.height),
                    selection: SelectionAppearance::new(focused == Some(index), true),
                    focused: focused == Some(index),
                    caret_visible,
                },
            );

            self.layouts.push(layout);
        }
    }
}

pub(crate) fn color_picker_text_input_style(
    style: &ColorPickerStyle,
    invalid: bool,
    appearance: Appearance,
) -> TextInputStyle {
    let colors = &style.colors;
    let base_style = appearance.text_input_style(FONT_SIZE_BODY);
    TextInputStyle {
        label_font_size: FONT_SIZE_HIDDEN,
        text_font_size: FONT_SIZE_BODY,
        padding_x: 6.0,
        padding_y: 5.0,
        border_radius: base_style.border_radius,
        border_width: base_style.border_width,
        focused_border_width: base_style.focused_border_width,
        line_height_factor: 1.15,
        caret_width: base_style.caret_width,
        single_line_layout_width: 100_000.0,
        single_line_scroll_padding: 4.0,
        single_line_text_align: TextInputSingleLineAlign::Center,
        reserve_trailing_text_space: false,
        trailing_text_gap: 3.0,
        font_families: FONT_FAMILIES,
        invalid,
        colors: TextInputColors {
            fill: colors.input_fill,
            border: colors.input_border,
            focused_border: colors.input_focus_border,
            invalid_border: colors.invalid_input_text,
            label: colors.muted_text,
            text: colors.input_text,
            invalid_text: colors.invalid_input_text,
            placeholder: if appearance.has_high_contrast() {
                colors.muted_text
            } else {
                Color::from_argb(
                    150,
                    colors.muted_text.r(),
                    colors.muted_text.g(),
                    colors.muted_text.b(),
                )
            },
            selection: base_style.colors.selection,
            unfocused_selection: base_style.colors.unfocused_selection,
            selected_text: base_style.colors.selected_text,
            preedit_text: colors.input_text,
            preedit_background: base_style.colors.preedit_background,
        },
    }
}

#[cfg(test)]
mod style_tests {
    use crate::{popup_runtime::color_picker::inputs::*, theme::CaretWidth};

    #[test]
    fn channel_fields_follow_live_caret_width_without_changing_their_chrome() {
        for base in [Appearance::Dark, Appearance::Light] {
            let appearance = base.with_caret_width(CaretWidth::new(8).unwrap());
            let style = appearance.color_picker_style();
            let normal = color_picker_text_input_style(&style, false, base);

            for invalid in [false, true] {
                let wide = color_picker_text_input_style(&style, invalid, appearance);
                assert_eq!(wide.caret_width, 8.0);
                assert_eq!(wide.padding_x, normal.padding_x);
                assert_eq!(wide.padding_y, normal.padding_y);
                assert_eq!(wide.colors.fill, normal.colors.fill);
                assert_eq!(wide.colors.text, normal.colors.text);
            }
        }
    }
}
