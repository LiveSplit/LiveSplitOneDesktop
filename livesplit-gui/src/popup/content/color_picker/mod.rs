//! Color-picker popup coordination, color publication and nested-menu effects.
//!
//! The request supplies color state and style. Child modules own windowless channel
//! validation, the retained text form, geometry and painting; this module publishes
//! their results in input order. The runner owns native windows and focus resolution.
//! Both hosts use window-local logical coordinates; the embedded form supplies
//! its layout origin. The runner owns the native window and popup hierarchy.
//! Paint callers supply resolved appearance for live input defaults; the request's
//! colors and initial editing state remain independent of that input.

pub(crate) mod fields;

use crate::popup::content::color_picker::fields::model::ColorPickerMode;
use crate::popup::content::color_picker::fields::{ColorInputEdit, ColorPickerInputs};
use crate::{
    AccessibilityBuilder, ClickSettings, EditingContext, FontContext, GuiResult, ImeCursorArea,
    PopupValue, Window, WindowId,
    accesskit::{ActionRequest, NodeId},
    appearance::theme::Appearance,
    graphics::{
        Canvas, Color, Point,
        color::editing::{ColorValue, PickedColor},
    },
    interaction::{
        bindings,
        events::{
            CursorIcon, ElementState, Ime, Key, KeyEvent, ModifiersState, MouseButton, NamedKey,
        },
    },
    popup::{
        PopupClose, PopupCommandProducer, PopupUpdate,
        content::{PopupAccessibilityInputs, PopupContent, PopupPaintInputs},
        drawing::material::PopupSurface,
    },
    text::editor::{
        EditCommand, KillBuffer,
        native::{Edit as NativeTextEdit, Frame as NativeTextFrame},
    },
    widgets::ColorPickerPopupRequest,
};
use dpi::{LogicalSize, PhysicalPosition};
use geometry::{ColorPickerDragTarget, ColorPickerGeometry};

mod accessibility;
mod editing;
mod embedded;

pub use embedded::{ColorEditor, ColorEditorHandle};
mod geometry;
mod navigation;
mod palette;
mod render;

// The nested text menu and IME cases exercise the portable engine.
#[cfg(all(test, not(native_text)))]
mod tests;

pub(crate) struct ColorPickerPopup {
    request: ColorPickerPopupRequest,
    origin: Point,
    draft: PickedColor,
    drag_target: Option<ColorPickerDragTarget>,
    // What only the selected editing engine needs (see `editing`). The native
    // engine keeps nothing here, so it never reads the slot.
    #[allow(dead_code)]
    editing: editing::State,
    hovered_input: Option<usize>,
    hovered_swatch: Option<usize>,
    hovered_mode_button: bool,
    eyedropper_hovered: bool,
    eyedropper_focused: bool,
    // Each opening addresses only this picker, even if native window IDs are reused.
    sample_source: crate::PopupSourceId,
    sample_commands: PopupCommandProducer,
    sample_deadline: Option<std::time::Instant>,
    cursor_position: Point,
    window_id: Option<WindowId>,
    window_screen_position: PhysicalPosition<i32>,
    window_scale_factor: f64,
    inputs: ColorPickerInputs,
    preserve_selection_on_next_blur: bool,
}

impl PopupContent for ColorPickerPopup {
    fn on_window_opened(&mut self, window: &Window) {
        self.window_id = Some(window.id());
        self.window_scale_factor = window.scale_factor();
        self.window_screen_position = window.surface_screen_position();
    }

    fn handle_result(&mut self, result: &crate::PopupResult) -> PopupUpdate {
        if let Some(PopupValue::Color(color)) = result.for_source(&self.sample_source) {
            return self.publish_color(color);
        }
        self.apply_editing_result(result)
    }

    fn panel_fill(&self, _appearance: Appearance) -> Color {
        self.request.style.colors.popup_fill
    }

    fn logical_size(&self) -> LogicalSize<f64> {
        Self::logical_size(self)
    }

    fn handle_cursor_moved(&mut self, position: Point) -> PopupUpdate {
        Self::handle_cursor_moved(self, position)
    }

    fn accessibility(
        &self,
        builder: &mut AccessibilityBuilder,
        _inputs: PopupAccessibilityInputs<'_>,
    ) -> Vec<NodeId> {
        self.accessibility_nodes(builder)
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> PopupUpdate {
        self.handle_accessibility_request(path, request)
    }

    fn handle_mouse_input(
        &mut self,
        state: ElementState,
        button: MouseButton,
        _position: Option<Point>,
        click_settings: ClickSettings,
    ) -> PopupUpdate {
        Self::handle_mouse_input(self, state, button, click_settings)
    }

    fn handle_modifiers_changed(&mut self, modifiers: ModifiersState) -> PopupUpdate {
        Self::handle_modifiers_changed(self, modifiers)
    }

    fn keyboard_event(
        &mut self,
        key: &KeyEvent,
        _: &Window,
        modifiers: ModifiersState,
    ) -> PopupUpdate {
        // Portable backends can deliver Tab as a key while native text hosts
        // deliver NextField. Both traverse the same sampler and channel fields.
        if key.state == ElementState::Pressed
            && key.logical_key == Key::Named(NamedKey::Tab)
            && !self.inputs.has_active_preedit()
            && let Some(update) = self.traverse_sampler(modifiers.contains(ModifiersState::SHIFT))
        {
            return update;
        }
        self.handle_keyboard_input(key)
    }

    fn handle_keyboard_input(&mut self, event: &KeyEvent) -> PopupUpdate {
        Self::handle_keyboard_input(self, event)
    }

    fn handle_ime(&mut self, event: Ime) -> PopupUpdate {
        Self::handle_ime(self, event)
    }

    fn handle_edit_command(
        &mut self,
        command: EditCommand,
        _repeat: bool,
        kill_buffer: &KillBuffer,
    ) -> PopupUpdate {
        // Match ordinary Escape: composition cancellation gets the first key;
        // without composition the popup closes instead of merely blurring a field.
        if command == EditCommand::Cancel && !self.inputs.has_active_preedit() {
            return PopupUpdate::close();
        }

        if let EditCommand::NextField { backwards } = command
            && let Some(update) = self.traverse_sampler(backwards)
        {
            return update;
        }
        if self.inputs.handle_edit_command(command, kill_buffer) {
            self.apply_text_input_state()
        } else {
            PopupUpdate::none()
        }
    }

    fn render(
        &mut self,
        canvas: &Canvas,
        fonts: &FontContext,
        width: f32,
        height: f32,
        caret_visible: bool,
        paint: PopupPaintInputs<'_>,
    ) -> GuiResult<()> {
        Self::render(
            self,
            canvas,
            fonts,
            width,
            height,
            caret_visible,
            PopupSurface {
                chrome: paint.chrome,
                appearance: paint.appearance,
                material: paint.material,
            },
        )
    }

    fn cursor_icon(&self) -> CursorIcon {
        Self::cursor_icon(self)
    }

    fn ime_allowed(&self) -> bool {
        Self::ime_allowed(self)
    }

    fn ime_cursor_area(&self) -> Option<ImeCursorArea> {
        Self::ime_cursor_area(self)
    }

    fn editing(&self) -> Option<EditingContext> {
        Self::editing(self)
    }

    fn present_native_text(&self, frame: &NativeTextFrame) {
        self.inputs.present_native_text(frame);
    }

    fn native_text(&mut self, edit: &NativeTextEdit) -> PopupUpdate {
        if self.inputs.native_text(edit) {
            self.apply_text_input_state()
        } else {
            PopupUpdate::none()
        }
    }
}

impl ColorPickerPopup {
    pub(crate) fn new(request: ColorPickerPopupRequest, producer: PopupCommandProducer) -> Self {
        let inputs = ColorPickerInputs::new(
            ColorPickerMode::Hex,
            request.color,
            request.clipboard.clone(),
        );
        Self {
            draft: PickedColor::new(request.color),
            request,
            origin: Point::default(),
            drag_target: None,
            sample_commands: producer.clone(),
            sample_source: crate::PopupSourceId::new(),
            sample_deadline: None,
            eyedropper_hovered: false,
            eyedropper_focused: false,
            editing: editing::State::new(producer),
            hovered_input: None,
            hovered_swatch: None,
            hovered_mode_button: false,
            cursor_position: Point::new(0.0, 0.0),
            window_id: None,
            window_screen_position: PhysicalPosition::new(0, 0),
            window_scale_factor: 1.0,
            inputs,
            preserve_selection_on_next_blur: false,
        }
    }

    pub(crate) fn logical_size(&self) -> LogicalSize<f64> {
        LogicalSize::new(self.request.logical_width.max(1.0), self.popup_height())
    }

    fn choose_preset(&mut self, index: usize) -> PopupUpdate {
        let Some(preset) = self.geometry().palette.get(index) else {
            return PopupUpdate::none();
        };
        let focus_changed = self.clear_text_input_focus();
        let mut update = self.publish_color(preset.apply(self.current_color()));
        update.redraw_popup |= focus_changed;
        update
    }

    fn traverse_sampler(&mut self, backwards: bool) -> Option<PopupUpdate> {
        let last = self.inputs.count() - 1;
        if self.eyedropper_focused {
            self.eyedropper_focused = false;
            self.inputs.focus(if backwards { last } else { 0 });
        } else if self
            .inputs
            .focused()
            .is_none_or(|i| i == if backwards { 0 } else { last })
        {
            self.clear_text_input_focus();
            self.eyedropper_focused = true;
        } else {
            return None;
        }
        Some(PopupUpdate::redraw_popup())
    }

    fn request_sample(&mut self) -> PopupUpdate {
        if let Some(owner) = self.window_id {
            if let Err(error) = self
                .sample_commands
                .pick_screen_color(owner, self.sample_source.clone())
            {
                crate::diagnostics::report(format_args!("Cannot request screen color: {error}"));
            }
        } else {
            // Accessibility or keyboard activation can precede all pointer input
            // in an embedded editor. One frame supplies its actual native owner.
            self.sample_deadline = Some(std::time::Instant::now());
        }
        PopupUpdate::redraw_popup()
    }

    fn current_color(&self) -> ColorValue {
        self.draft.color()
    }

    fn geometry(&self) -> ColorPickerGeometry<'_> {
        ColorPickerGeometry::new(
            &self.request.style,
            self.request.logical_width as f32,
            self.inputs.mode(),
        )
        .at(self.origin)
    }

    fn popup_height(&self) -> f64 {
        self.geometry().popup_height()
    }

    fn sync_inputs_from_color(&mut self, preserve_focused: bool) -> bool {
        self.inputs.synchronize(self.draft, preserve_focused)
    }

    fn clear_text_input_focus(&mut self) -> bool {
        let preserve_selection = self.preserve_selection_on_next_blur;
        self.preserve_selection_on_next_blur = false;
        let changed = self.inputs.blur(preserve_selection);
        self.sync_inputs_from_color(false) || changed
    }

    fn apply_text_input_state(&mut self) -> PopupUpdate {
        let color = self.current_color();

        let parsed = match self.inputs.edited_color(self.draft) {
            ColorInputEdit::Unfocused => {
                return PopupUpdate::from(self.sync_inputs_from_color(false));
            }
            ColorInputEdit::Invalid => None,
            ColorInputEdit::Color(color) => Some(color),
        };

        // Publish before synchronizing other drafts, just as for pointer edits.
        // The form owns validation but never publishes through a hidden handle.
        let redraw_owner = parsed.is_some_and(|draft| {
            self.draft = draft;
            draft.color() != color
        });
        // This input event already redraws the popup unconditionally.
        let _ = self.sync_inputs_from_color(true);
        PopupUpdate {
            result: redraw_owner.then_some(PopupValue::Color(self.current_color())),
            redraw_popup: true,
            redraw_owner,
            close: PopupClose::None,
        }
    }

    fn update_hover_state(&mut self, width: f32, height: f32) -> bool {
        let hovered_input = self
            .geometry()
            .hit_input(width, height, self.cursor_position);
        let hovered_swatch = self
            .geometry()
            .hit_swatch(width, height, self.cursor_position);

        let hovered_mode_button = self
            .geometry()
            .mode_button_rect(width, height)
            .contains_point_inclusive(self.cursor_position);

        let hovered = self
            .geometry()
            .eyedropper_rect(height)
            .contains(self.cursor_position);
        let changed = std::mem::replace(&mut self.eyedropper_hovered, hovered) != hovered
            || hovered_input != self.hovered_input
            || hovered_swatch != self.hovered_swatch
            || hovered_mode_button != self.hovered_mode_button;
        self.hovered_input = hovered_input;
        self.hovered_swatch = hovered_swatch;
        self.hovered_mode_button = hovered_mode_button;
        changed
    }

    fn update_color_from_point(
        &mut self,
        width: f32,
        height: f32,
        point: Point,
        target: ColorPickerDragTarget,
    ) -> bool {
        let color = self
            .geometry()
            .color_at_point(width, height, point, target, self.draft);
        let changed = std::mem::replace(&mut self.draft, color) != color;
        // The color-change flag owns repaint; synchronization returns draft-change metadata.
        let _ = self.sync_inputs_from_color(false);
        changed
    }

    pub(crate) fn handle_cursor_moved(&mut self, position: Point) -> PopupUpdate {
        self.cursor_position = position;
        let width = self.request.logical_width as f32;
        let height = self.popup_height() as f32;

        let mut changed = self.update_hover_state(width, height);
        changed |= self.inputs.handle_cursor_moved(position);
        let mut redraw_owner = false;

        if let Some(target) = self.drag_target {
            let before = self.current_color();
            changed |= self.update_color_from_point(width, height, position, target);
            redraw_owner = self.current_color() != before;
        }

        PopupUpdate {
            result: redraw_owner.then_some(PopupValue::Color(self.current_color())),
            redraw_popup: changed,
            redraw_owner,
            close: PopupClose::None,
        }
    }

    pub(crate) fn handle_mouse_input(
        &mut self,
        state: ElementState,
        button: MouseButton,
        click_settings: ClickSettings,
    ) -> PopupUpdate {
        let width = self.request.logical_width as f32;
        let height = self.popup_height() as f32;

        if bindings::context_menu_mouse_requested(state, button) {
            return self.interpret_context_press(state, button, click_settings);
        }

        if button != MouseButton::Left {
            return PopupUpdate::none();
        }

        match state {
            ElementState::Pressed => {
                self.eyedropper_focused = false;
                if self
                    .geometry()
                    .eyedropper_rect(height)
                    .contains(self.cursor_position)
                {
                    self.clear_text_input_focus();
                    return self.request_sample();
                }
                if let Some(target) =
                    self.geometry()
                        .hit_drag_target(width, height, self.cursor_position)
                {
                    self.drag_target = Some(target);
                    let redraw_popup = self.clear_text_input_focus()
                        | self.update_color_from_point(width, height, self.cursor_position, target)
                        | self.update_hover_state(width, height);
                    return PopupUpdate {
                        result: None,
                        redraw_popup,
                        redraw_owner: true,
                        close: PopupClose::None,
                    }
                    .with_result(PopupValue::Color(self.current_color()));
                }

                if self.inputs.contains(self.cursor_position) {
                    let changed = self
                        .inputs
                        .handle_mouse_input(state, button, click_settings)
                        | self.update_hover_state(width, height);
                    return PopupUpdate::from(changed);
                }

                if self
                    .geometry()
                    .mode_button_rect(width, height)
                    .contains_point_inclusive(self.cursor_position)
                {
                    self.inputs.next_mode(self.draft);
                    // Mode switching already requests an unconditional popup redraw.
                    let _ = self.update_hover_state(width, height);
                    return PopupUpdate::redraw_popup();
                }

                if let Some(index) = self
                    .geometry()
                    .hit_swatch(width, height, self.cursor_position)
                {
                    let mut update = self.choose_preset(index);
                    update.redraw_popup |= self.update_hover_state(width, height);
                    return update;
                }

                PopupUpdate::from(
                    self.clear_text_input_focus() | self.update_hover_state(width, height),
                )
            }
            ElementState::Released => {
                let changed = self.drag_target.take().is_some()
                    | self
                        .inputs
                        .handle_mouse_input(state, button, click_settings);
                PopupUpdate::from(changed)
            }
        }
    }

    pub(crate) fn handle_modifiers_changed(&mut self, modifiers: ModifiersState) -> PopupUpdate {
        self.inputs.handle_modifiers_changed(modifiers);
        PopupUpdate::none()
    }

    pub(crate) fn handle_keyboard_input(&mut self, event: &KeyEvent) -> PopupUpdate {
        // The platform's menu-key policy decides which edge opens a focused
        // field's menu: Windows acts on the Menu key's release, as
        // DefWindowProc does, so this must run before releases are ignored.
        if let Some(update) = self.open_keyboard_context_menu(event) {
            return update;
        }

        // A nested text menu can close and return keyboard targeting here before
        // Escape is released. Only its press belongs to a dismissal action; the
        // release must not dismiss this surviving parent as well.
        if event.state != ElementState::Pressed {
            return PopupUpdate::none();
        }

        // Escape belongs to the popup rather than the field's ordinary blur
        // action. Keep IME cancellation first so an in-progress composition can
        // be cancelled without also dismissing its picker or publishing a draft.
        if event.logical_key == Key::Named(NamedKey::Escape) && !self.inputs.has_active_preedit() {
            return PopupUpdate::close();
        }

        if self.eyedropper_focused
            && matches!(
                event.logical_key.as_ref(),
                Key::Named(NamedKey::Enter) | Key::Character(" ")
            )
        {
            return self.request_sample();
        }
        if self.inputs.handle_keyboard_input(event) {
            return self.apply_text_input_state();
        }

        PopupUpdate::none()
    }

    pub(crate) fn handle_ime(&mut self, event: Ime) -> PopupUpdate {
        if self.inputs.handle_ime(event) {
            self.apply_text_input_state()
        } else {
            PopupUpdate::none()
        }
    }

    pub(crate) fn ime_allowed(&self) -> bool {
        self.inputs.ime_allowed()
    }

    pub(crate) fn ime_cursor_area(&self) -> Option<ImeCursorArea> {
        self.inputs.ime_cursor_area()
    }

    pub(crate) fn editing(&self) -> Option<EditingContext> {
        self.inputs.editing()
    }

    pub(crate) fn cursor_icon(&self) -> CursorIcon {
        let width = self.request.logical_width as f32;
        let height = self.popup_height() as f32;

        if self
            .geometry()
            .hit_input(width, height, self.cursor_position)
            .is_some()
        {
            return CursorIcon::Text;
        }

        if self.eyedropper_hovered
            || self
                .geometry()
                .mode_button_rect(width, height)
                .contains_point_inclusive(self.cursor_position)
            || self
                .geometry()
                .hit_swatch(width, height, self.cursor_position)
                .is_some()
        {
            CursorIcon::Pointer
        } else {
            CursorIcon::Default
        }
    }
}
