//! Color-picker popup coordination, color publication and nested-menu effects.
//!
//! The request supplies color state and style. Child modules own windowless channel
//! validation, the retained text form, geometry and painting; this module publishes
//! their results in input order. The runner owns native windows and focus resolution.
//! Input geometry uses popup-local logical units; content does not own native window
//! or popup hierarchy lifetimes.
//! Paint callers supply resolved appearance for live input defaults; the request's
//! colors and controller/clipboard construction remain independent of that input.

use crate::{
    ClickSettings, EditingContext, FontContext, GuiResult, ImeCursorArea, PopupValue,
    color_model::{ColorValue, PREDEFINED_COLORS},
    diagnostics,
    platform::{input, popup::PopupHandle},
    popup_runtime::{
        PopupClose, PopupCommandProducer, PopupSourceId, PopupUpdate, PopupWindow,
        content::{PopupContent, PopupPaintInputs},
        geometry::rect_contains,
    },
    text_input::{EditCommand, KillBuffer, TextInputContextMenuAction, TextInputContextMenuState},
    theme::Appearance,
    widgets::{
        ColorPickerPopupRequest, PopupMenuInitialSelection, TextInputContextMenuPopupRequest,
    },
    window_surface_screen_position,
};
use geometry::{ColorPickerDragTarget, ColorPickerGeometry};
use input_model::ColorPickerMode;
use inputs::{ColorInputEdit, ColorPickerInputs};
use skia_safe::{Canvas, Color, Point};
use winit::{
    cursor::CursorIcon,
    dpi::{LogicalSize, PhysicalPosition},
    event::{ElementState, Ime, KeyEvent, MouseButton},
    keyboard::{Key, ModifiersState, NamedKey},
    window::{Window, WindowId},
};

mod geometry;
mod input_model;
mod inputs;
mod render;

#[cfg(test)]
mod tests;

const TEXT_INPUT_CONTEXT_MENU_WIDTH: f64 = 188.0;

pub(crate) struct ColorPickerPopup {
    request: ColorPickerPopupRequest,
    drag_target: Option<ColorPickerDragTarget>,
    context_menu_source_id: PopupSourceId,
    hovered_input: Option<usize>,
    hovered_swatch: Option<usize>,
    hovered_mode_button: bool,
    cursor_position: Point,
    window_id: Option<WindowId>,
    window_screen_position: PhysicalPosition<i32>,
    window_scale_factor: f64,
    native_handle: Option<PopupHandle>,
    inputs: ColorPickerInputs,
    preserve_selection_on_next_blur: bool,
    // A nested context menu uses the same queue as its picker, without retaining
    // the consumer or creating a queue -> prepared-content -> queue cycle.
    producer: PopupCommandProducer,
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
            paint.appearance,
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
}

impl ColorPickerPopup {
    pub(crate) fn new(request: ColorPickerPopupRequest, producer: PopupCommandProducer) -> Self {
        let inputs = ColorPickerInputs::new(ColorPickerMode::Hex, request.color);
        Self {
            request,
            drag_target: None,
            context_menu_source_id: PopupSourceId::new(),
            hovered_input: None,
            hovered_swatch: None,
            hovered_mode_button: false,
            cursor_position: Point::new(0.0, 0.0),
            window_id: None,
            window_screen_position: PhysicalPosition::new(0, 0),
            window_scale_factor: 1.0,
            native_handle: None,
            inputs,
            preserve_selection_on_next_blur: false,
            producer,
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

    pub(crate) fn native_owner(&self) -> Option<PopupHandle> {
        self.request.native_owner
    }

    pub(crate) fn border_radius(&self) -> f32 {
        self.request.style.popup_border_radius
    }

    pub(crate) fn on_window_opened(
        &mut self,
        window: &dyn Window,
        native_handle: Option<PopupHandle>,
    ) {
        self.window_id = Some(window.id());
        self.window_scale_factor = window.scale_factor();
        self.window_screen_position = window_surface_screen_position(window);
        self.native_handle = native_handle;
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
        let Some(PopupValue::TextInput(action)) = result.for_source(&self.context_menu_source_id)
        else {
            return PopupUpdate::none();
        };

        self.preserve_selection_on_next_blur = false;

        let action_changed = self.inputs.apply_context_menu_action(action);

        if action != TextInputContextMenuAction::Copy && action_changed {
            self.apply_text_input_state()
        } else if action_changed {
            PopupUpdate::redraw_popup()
        } else {
            PopupUpdate::none()
        }
    }

    fn context_menu_popup_request(
        &self,
        state: TextInputContextMenuState,
        position: Point,
    ) -> Option<TextInputContextMenuPopupRequest> {
        Some(TextInputContextMenuPopupRequest {
            state,
            initial_selection: PopupMenuInitialSelection::None,
            logical_position: position,
            screen_position: PhysicalPosition::new(
                self.window_screen_position.x
                    + (position.x as f64 * self.window_scale_factor).round() as i32,
                self.window_screen_position.y
                    + (position.y as f64 * self.window_scale_factor).round() as i32,
            ),
            logical_width: TEXT_INPUT_CONTEXT_MENU_WIDTH,
            native_owner: self.native_handle,
        })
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

    fn publish_context_menu(
        &mut self,
        window_id: WindowId,
        request: TextInputContextMenuPopupRequest,
    ) -> PopupUpdate {
        if let Err(error) = self
            .producer
            .request_popup_open(PopupWindow::text_input_context_menu(
                self.context_menu_source_id.clone(),
                window_id,
                request,
            ))
        {
            diagnostics::report(format_args!(
                "Failed to request color-picker context menu: {error}"
            ));
            return PopupUpdate::none();
        }

        // Preserve selection only when a child can actually take focus. Queue
        // publication invokes no callbacks, so this still precedes native focus.
        self.preserve_selection_on_next_blur = true;
        PopupUpdate::redraw_popup()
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
            let menu_state = self.inputs.prepare_context_menu(self.cursor_position);
            let Some(menu_state) = menu_state else {
                return PopupUpdate::none();
            };

            let Some(window_id) = self.window_id else {
                return PopupUpdate::none();
            };

            let Some(request) = self.context_menu_popup_request(menu_state, self.cursor_position)
            else {
                return PopupUpdate::none();
            };

            return self.publish_context_menu(window_id, request);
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

        if self.inputs.context_menu_requested(event) {
            let Some((index, state)) = self.inputs.focused_context_menu() else {
                return PopupUpdate::none();
            };

            let Some(window) = self.window_id else {
                return PopupUpdate::none();
            };

            let rect = self.geometry().input_rect(
                index,
                self.request.logical_width as f32,
                self.popup_height() as f32,
            );

            let Some(mut request) =
                self.context_menu_popup_request(state, Point::new(rect.left, rect.bottom))
            else {
                return PopupUpdate::none();
            };

            request.initial_selection = PopupMenuInitialSelection::FirstSelectable;
            return self.publish_context_menu(window, request);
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
