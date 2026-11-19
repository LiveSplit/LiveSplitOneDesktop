//! Color-picker popup coordination, color publication and nested-menu effects.
//!
//! The request supplies color state and style. Child modules own windowless channel
//! validation, the retained text form, geometry and painting; this module publishes
//! their results in input order. The runner owns native windows and focus resolution.
//! Input geometry uses popup-local logical units; content does not own native window
//! or popup hierarchy lifetimes.
//! Paint callers supply resolved appearance for live input defaults; the request's
//! colors and initial editing state remain independent of that input.

use crate::{
    AccessibilityBuilder, ClickSettings, EditingContext, FontContext, GuiResult, ImeCursorArea,
    PopupValue, Window, WindowId,
    accesskit::{ActionRequest, NodeId},
    color_model::{ColorValue, PREDEFINED_COLORS},
    graphics::{Canvas, Color, Point},
    input::{CursorIcon, ElementState, Ime, Key, KeyEvent, ModifiersState, MouseButton, NamedKey},
    platform::input,
    popup_runtime::{
        PopupClose, PopupCommandProducer, PopupUpdate,
        content::{PopupAccessibilityInputs, PopupContent, PopupPaintInputs},
        geometry::rect_contains,
        material::PopupSurface,
    },
    text_input::{
        EditCommand, KillBuffer,
        native::{Edit as NativeTextEdit, Frame as NativeTextFrame},
    },
    theme::Appearance,
    widgets::ColorPickerPopupRequest,
};
use dpi::{LogicalSize, PhysicalPosition};
use geometry::{ColorPickerDragTarget, ColorPickerGeometry};
use input_model::ColorPickerMode;
use inputs::{ColorInputEdit, ColorPickerInputs};

mod accessibility;
mod editing;
mod geometry;
mod input_model;
mod inputs;
mod render;

// The nested text menu and IME cases exercise the portable engine.
#[cfg(all(test, not(native_text)))]
mod tests;

pub(crate) struct ColorPickerPopup {
    request: ColorPickerPopupRequest,
    drag_target: Option<ColorPickerDragTarget>,
    // What only the selected editing engine needs (see `editing`). The native
    // engine keeps nothing here, so it never reads the slot.
    #[allow(dead_code)]
    editing: editing::State,
    hovered_input: Option<usize>,
    hovered_swatch: Option<usize>,
    hovered_mode_button: bool,
    cursor_position: Point,
    window_id: Option<WindowId>,
    window_screen_position: PhysicalPosition<i32>,
    window_scale_factor: f64,
    inputs: ColorPickerInputs,
    preserve_selection_on_next_blur: bool,
}

impl PopupContent for ColorPickerPopup {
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
        click_settings: ClickSettings,
    ) -> PopupUpdate {
        Self::handle_mouse_input(self, state, button, click_settings)
    }

    fn handle_modifiers_changed(&mut self, modifiers: ModifiersState) -> PopupUpdate {
        Self::handle_modifiers_changed(self, modifiers)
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
            request,
            drag_target: None,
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

    pub(crate) fn screen_position(&self) -> PhysicalPosition<i32> {
        self.request.screen_position
    }

    pub(crate) fn logical_size(&self) -> LogicalSize<f64> {
        LogicalSize::new(self.request.logical_width.max(1.0), self.popup_height())
    }

    pub(crate) fn logical_position(&self) -> Point {
        self.request.logical_position
    }

    pub(crate) fn border_radius(&self) -> f32 {
        self.request.style.popup_border_radius
    }

    pub(crate) fn on_window_opened(&mut self, window: &Window) {
        self.window_id = Some(window.id());
        self.window_scale_factor = window.scale_factor();
        self.window_screen_position = window.surface_screen_position();
    }

    fn set_color(&mut self, color: ColorValue) -> bool {
        let changed = self.request.color != color;
        self.request.color = color;
        changed
    }

    fn current_color(&self) -> ColorValue {
        self.request.color
    }

    fn geometry(&self) -> ColorPickerGeometry<'_> {
        ColorPickerGeometry::new(
            &self.request.style,
            self.request.logical_width as f32,
            self.inputs.mode(),
        )
    }

    fn popup_height(&self) -> f64 {
        self.geometry().popup_height()
    }

    fn sync_inputs_from_color(&mut self, preserve_focused: bool) -> bool {
        let color = self.current_color();
        self.inputs.synchronize(color, preserve_focused)
    }

    fn clear_text_input_focus(&mut self) -> bool {
        let preserve_selection = self.preserve_selection_on_next_blur;
        self.preserve_selection_on_next_blur = false;
        let changed = self.inputs.blur(preserve_selection);
        self.sync_inputs_from_color(false) || changed
    }

    fn apply_text_input_state(&mut self) -> PopupUpdate {
        let color = self.current_color();

        let parsed = match self.inputs.edited_color(color) {
            ColorInputEdit::Unfocused => {
                return PopupUpdate::from(self.sync_inputs_from_color(false));
            }
            ColorInputEdit::Invalid => None,
            ColorInputEdit::Color(color) => Some(color),
        };

        // Publish before synchronizing other drafts, just as for pointer edits.
        // The form owns validation but never publishes through a hidden handle.
        let redraw_owner = parsed.is_some_and(|color| self.set_color(color));
        // This input event already redraws the popup unconditionally.
        let _ = self.sync_inputs_from_color(true);
        PopupUpdate {
            result: redraw_owner.then_some(PopupValue::Color(self.current_color())),
            redraw_popup: true,
            redraw_owner,
            close: PopupClose::None,
        }
    }

    pub(crate) fn handle_result(&mut self, result: &crate::PopupResult) -> PopupUpdate {
        self.apply_editing_result(result)
    }

    fn update_hover_state(&mut self, width: f32, height: f32) -> bool {
        let hovered_input = self
            .geometry()
            .hit_input(width, height, self.cursor_position);
        let hovered_swatch = self
            .geometry()
            .hit_swatch(width, height, self.cursor_position);

        let hovered_mode_button = rect_contains(
            self.geometry().mode_button_rect(width, height),
            self.cursor_position,
        );

        let changed = hovered_input != self.hovered_input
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
        let color =
            self.geometry()
                .color_at_point(width, height, point, target, self.current_color());
        let changed = self.set_color(color);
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
            let color_changed = self.update_color_from_point(width, height, position, target);
            changed |= color_changed;
            redraw_owner |= color_changed;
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

        if input::context_menu_mouse_requested(state, button) {
            return self.interpret_context_press(state, button, click_settings);
        }

        if button != MouseButton::Left {
            return PopupUpdate::none();
        }

        match state {
            ElementState::Pressed => {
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

                if rect_contains(
                    self.geometry().mode_button_rect(width, height),
                    self.cursor_position,
                ) {
                    let color = self.current_color();
                    self.inputs.next_mode(color);
                    // Mode switching already requests an unconditional popup redraw.
                    let _ = self.update_hover_state(width, height);
                    return PopupUpdate::redraw_popup();
                }

                if let Some(index) = self
                    .geometry()
                    .hit_swatch(width, height, self.cursor_position)
                {
                    let redraw_popup = self.clear_text_input_focus()
                        | self.set_color(PREDEFINED_COLORS[index])
                        | self.sync_inputs_from_color(false);
                    // Swatch selection owns the returned color and popup invalidation.
                    let _ = self.update_hover_state(width, height);
                    return PopupUpdate {
                        result: None,
                        redraw_popup,
                        redraw_owner: true,
                        close: PopupClose::None,
                    }
                    .with_result(PopupValue::Color(self.current_color()));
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

        if rect_contains(
            self.geometry().mode_button_rect(width, height),
            self.cursor_position,
        ) || self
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
