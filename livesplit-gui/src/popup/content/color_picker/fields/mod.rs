//! Retained color-picker text form and text-controller integration.
//!
//! Owns the controller, field drafts, each field's shared native body and the
//! hit/IME layouts on the UI thread. The bodies are the same component the
//! text-input widget uses, so channel fields present and edit their text
//! natively exactly like every other field. Native
//! menu publication and color effects belong to the popup; an edit returns an
//! explicit proposal so publication can still precede synchronization. Geometry must match the
//! current mode; drawing reuses layout storage without copying validity or bounds.

pub(crate) mod model;

use crate::{
    EditingContext, FontContext, ImeCursorArea, TextClipboard,
    appearance::theme::{Appearance, FONT_FAMILIES, FONT_SIZE_BODY, FONT_SIZE_HIDDEN},
    graphics::{
        Canvas, Color, Point, Size,
        color::editing::{ColorValue, PickedColor},
    },
    interaction::events::{Ime, KeyEvent, ModifiersState},
    popup::content::color_picker::{
        fields::model::{ColorInputFields, ColorPickerMode},
        geometry::ColorPickerGeometry,
    },
    text::editor::{
        FieldPointer, SelectionAppearance, TextInput, TextInputCaption, TextInputColors,
        TextInputContent, TextInputController, TextInputLayout, TextInputProps, TextInputStyle,
        accessibility::EditableField,
        body::NativeBody,
        native::{Edit as NativeTextEdit, Frame as NativeTextFrame, Keys},
    },
    widgets::{ColorPickerLabels, ColorPickerStyle},
};

mod editing;

// These fixtures drive the portable editor's pointer, IME and menu behavior.
#[cfg(all(test, not(native_text)))]
mod tests;

#[cfg(test)]
mod edit_tests;

pub(crate) enum ColorInputEdit {
    Unfocused,
    Invalid,
    Color(PickedColor),
}

pub(crate) struct ColorPickerInputs {
    // The controller/clipboard still releases before retained field and paragraph
    // resources. Field validity now lives with its channel, not a parallel vector.
    controller: TextInputController,
    fields: ColorInputFields,
    // One body per field of the current mode, replaced with the fields. Native
    // view state is presentation, so it stays out of the windowless field model.
    bodies: Vec<NativeBody>,
    layouts: Vec<TextInputLayout>,
    #[cfg(win32_backend)]
    painted_revisions: Vec<u64>,
    pub(crate) viewport: Option<crate::graphics::Rect>,
}

fn bodies_for(fields: &ColorInputFields) -> Vec<NativeBody> {
    fields
        .fields()
        .iter()
        .map(|_| NativeBody::bind(crate::text::editor::NATIVE_EDITING))
        .collect()
}

impl ColorPickerInputs {
    pub(crate) fn new(mode: ColorPickerMode, color: ColorValue, clipboard: TextClipboard) -> Self {
        Self::with_controller(mode, color, TextInputController::with_clipboard(clipboard))
    }

    #[cfg(all(test, not(native_text)))]
    pub(crate) fn without_clipboard(mode: ColorPickerMode, color: ColorValue) -> Self {
        Self::with_controller(
            mode,
            color,
            crate::text::editor::controller_without_clipboard(),
        )
    }

    fn with_controller(
        mode: ColorPickerMode,
        color: ColorValue,
        mut controller: TextInputController,
    ) -> Self {
        let mut fields = ColorInputFields::new(mode, PickedColor::new(color));
        controller.set_focused_field(fields.fields_mut(), None);
        Self {
            controller,
            bodies: bodies_for(&fields),
            fields,
            layouts: Vec::new(),
            #[cfg(win32_backend)]
            painted_revisions: Vec::new(),
            viewport: None,
        }
    }

    #[cfg(win32_backend)]
    pub(crate) fn invalidate_geometry(&mut self) {
        self.painted_revisions.clear();
    }

    pub(crate) fn mode(&self) -> ColorPickerMode {
        self.fields.mode()
    }

    pub(crate) fn next_mode(&mut self, color: PickedColor) {
        self.reset(self.mode().next(), color);
    }

    pub(crate) fn reset(&mut self, mode: ColorPickerMode, color: PickedColor) {
        self.fields = ColorInputFields::new(mode, color);
        self.bodies = bodies_for(&self.fields);
        self.layouts.clear();
        self.controller
            .set_focused_field(self.fields.fields_mut(), None);
    }

    pub(crate) fn synchronize(&mut self, color: PickedColor, preserve_focused: bool) -> bool {
        let focused = if preserve_focused {
            self.controller.focused_field()
        } else {
            None
        };

        self.fields.synchronize(color, focused)
    }

    pub(crate) fn edited_color(&mut self, color: PickedColor) -> ColorInputEdit {
        let Some(index) = self.controller.focused_field() else {
            return ColorInputEdit::Unfocused;
        };

        match self.fields.parsed_edit(index, color) {
            Some(color) => ColorInputEdit::Color(color),
            None => ColorInputEdit::Invalid,
        }
    }

    /// The number of inputs the current mode shows.
    pub(crate) fn count(&self) -> usize {
        self.fields.fields().len()
    }

    pub(crate) fn input(&self, index: usize) -> &TextInput {
        &self.fields.fields()[index].input
    }

    pub(crate) fn set_accessibility_selection(
        &mut self,
        index: usize,
        anchor: usize,
        caret: usize,
    ) {
        self.fields.fields_mut()[index]
            .input
            .set_accessibility_selection(anchor, caret);
    }

    pub(crate) fn accessible_field(&self, index: usize) -> EditableField<'_> {
        EditableField {
            input: self.input(index),
            document: &self.bodies[index].document,
            layout: self.layouts.get(index),
            viewport: self.viewport,
        }
    }

    /// The text of the input at `index`, a draft while it is focused.
    pub(crate) fn text(&self, index: usize) -> &str {
        self.input(index).text()
    }

    pub(crate) fn unit(&self, index: usize) -> &'static str {
        self.fields.fields()[index].data.unit()
    }

    pub(crate) fn validation_error<'a>(
        &self,
        index: usize,
        labels: &'a ColorPickerLabels,
    ) -> Option<&'a str> {
        self.fields.fields()[index].data.validation_error(labels)
    }

    pub(crate) fn focused(&self) -> Option<usize> {
        self.controller.focused_field()
    }

    /// Focus the input at `index`, as clicking it does. Returns whether the
    /// focus changed.
    pub(crate) fn focus(&mut self, index: usize) -> bool {
        if self.focused() == Some(index) {
            return false;
        }

        self.controller
            .set_focused_field(self.fields.fields_mut(), Some(index));
        true
    }

    /// Tab selects the whole channel so typing replaces its displayed value.
    pub(crate) fn select_all(&mut self, index: usize) {
        self.controller
            .focus_field_and_select_all(self.fields.fields_mut(), Some(index));
    }

    /// Apply assistive technology's replacement to the retained draft before
    /// parsing, just like a keyboard edit. Keeping fractional and invalid
    /// drafts prevents a later selection command from reparsing rounded text.
    pub(crate) fn replace_text(&mut self, index: usize, text: &str) {
        self.focus(index);
        let input = &mut self.fields.fields_mut()[index].input;
        input.select_all();
        input.replace_selection(text);
    }

    pub(crate) fn blur(&mut self, preserve_selection: bool) -> bool {
        self.controller
            .blur(self.fields.fields_mut(), !preserve_selection)
    }

    pub(crate) fn handle_keyboard_input(&mut self, event: &KeyEvent) -> bool {
        self.controller
            .handle_keyboard_input(self.fields.fields_mut(), &self.layouts, event)
    }

    pub(crate) fn handle_ime(&mut self, event: Ime) -> bool {
        self.controller
            .handle_ime_event(self.fields.fields_mut(), event)
    }

    pub(crate) fn handle_pointer(
        &mut self,
        event: FieldPointer,
        source: Option<&dyn crate::TextDragSource>,
    ) -> bool {
        self.controller
            .handle_pointer(self.fields.fields_mut(), &self.layouts, event, source, None)
    }

    pub(crate) fn captures_pointer(&self) -> bool {
        self.controller.captures_pointer()
    }

    pub(crate) fn text_drop(&mut self, drop: crate::TextDrop<'_>) -> bool {
        self.controller
            .text_drop(self.fields.fields_mut(), &self.layouts, None, drop)
    }

    pub(crate) fn finish_text_move(&mut self, origin: &std::rc::Rc<crate::TextDragOrigin>) -> bool {
        self.controller
            .finish_text_move(self.fields.fields_mut(), origin)
    }

    pub(crate) fn contains(&self, position: Point) -> bool {
        self.layouts.iter().any(|layout| layout.contains(position))
    }

    pub(crate) fn handle_modifiers_changed(&mut self, modifiers: ModifiersState) {
        self.controller.handle_modifiers_changed(modifiers);
    }

    pub(crate) fn ime_allowed(&self) -> bool {
        self.controller.ime_allowed()
    }

    pub(crate) fn editing(&self) -> Option<EditingContext> {
        let mut context = self.controller.editing(self.fields.fields())?;
        // As in the widget, the native editor takes over from the focusing
        // press, so the candidate makes the lease follow focus.
        if let Some(index) = self.controller.focused_field()
            && let (Some(field), Some(body)) =
                (self.fields.fields().get(index), self.bodies.get(index))
        {
            context.native = body.candidate(&field.input, false);
        }
        Some(context)
    }

    pub(crate) fn present_native_text(&self, frame: &NativeTextFrame) {
        for (field, body) in self.fields.fields().iter().zip(&self.bodies) {
            body.collect(&field.input, false, frame);
        }
    }

    /// A cross-field move can publish a value for the field just blurred.
    pub(crate) fn native_text(&mut self, edit: &NativeTextEdit) -> bool {
        let focus = self.controller.editing(self.fields.fields());
        let index = self.controller.focused_field();
        self.fields
            .fields_mut()
            .iter_mut()
            .zip(&self.bodies)
            .enumerate()
            .any(|(i, (field, body))| {
                let token = focus
                    .as_ref()
                    .filter(|_| Some(i) == index)
                    .map(|context| &context.target);
                body.project_edit(&mut field.input, token, edit)
            })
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

        #[cfg(win32_backend)]
        self.painted_revisions.clear();
        for (index, (field, body)) in self
            .fields
            .fields_mut()
            .iter_mut()
            .zip(&mut self.bodies)
            .enumerate()
        {
            let style =
                color_picker_text_input_style(geometry.style, field.data.invalid(), appearance);

            // Channel fields have no inline completion, choices or grid keys.
            let layout = body.draw(
                canvas,
                fonts,
                &mut field.input,
                &style,
                TextInputProps {
                    caption: TextInputCaption::None,
                    inline_preview: None,
                    trailing_text: field.data.unit(),
                    spin_buttons: None,
                    suggestion_button: false,
                    status: None,
                    trailing_button_width: 0.0,
                    outer_rect: geometry.input_rect(index, size.width, size.height),
                    selection: SelectionAppearance::new(focused == Some(index), true),
                    focused: focused == Some(index),
                    caret_visible,
                },
                Keys::default(),
            );

            #[cfg(win32_backend)]
            self.painted_revisions.push(field.input.revision());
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
        text_font_size: base_style.text_font_size,
        padding_x: 6.0,
        padding_y: 5.0,
        border_radius: base_style.border_radius,
        border_width: base_style.border_width,
        focused_border_width: base_style.focused_border_width,
        line_height_factor: 1.15,
        caret_width: base_style.caret_width,
        single_line_layout_width: 100_000.0,
        single_line_scroll_padding: 4.0,
        // Compact boxes sized for their values, centered under their labels.
        content: TextInputContent::CompactNumber,
        reserve_trailing_text_space: false,
        trailing_text_gap: 3.0,
        font_families: FONT_FAMILIES,
        invalid,
        caret: base_style.caret,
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

#[cfg(win32_backend)]
impl crate::text::editor::editing::retained::Model
    for std::rc::Weak<std::cell::RefCell<ColorPickerInputs>>
{
    fn token(&self) -> Option<crate::text::editor::editing::Token> {
        Some(self.upgrade()?.try_borrow().ok()?.editing()?.target)
    }

    fn visit(
        &self,
        body: &mut dyn FnMut(
            &mut crate::text::editor::TextInput,
            crate::text::editor::editing::retained::Layout<'_>,
        ),
    ) -> Option<()> {
        let inputs = self.upgrade()?;
        let mut inputs = inputs.try_borrow_mut().ok()?;
        let index = inputs.focused()?;
        let ColorPickerInputs {
            fields,
            layouts,
            painted_revisions,
            viewport,
            ..
        } = &mut *inputs;
        let input = &mut fields.fields_mut().get_mut(index)?.input;
        let layout = layouts
            .get(index)
            .filter(|_| painted_revisions.get(index) == Some(&input.revision()));
        body(input, layout.map(|l| (l, *viewport)));
        Some(())
    }
}

#[cfg(test)]
mod style_tests {
    use crate::{
        appearance::theme::CaretWidth, popup::content::color_picker::fields::*,
        text::editor::TextInputSingleLineAlign,
    };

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

    #[test]
    fn channel_fields_center_compact_numbers_under_their_labels() {
        let appearance = Appearance::Dark;
        let style =
            color_picker_text_input_style(&appearance.color_picker_style(), false, appearance);
        assert_eq!(style.content, TextInputContent::CompactNumber);
        assert_eq!(style.content.alignment(), TextInputSingleLineAlign::Center);
    }
}
