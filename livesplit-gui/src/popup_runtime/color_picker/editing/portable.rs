//! The channel fields' custom context menu.

use crate::{
    ClickSettings, PopupResult, PopupSourceId, PopupValue, WindowId, diagnostics,
    graphics::Point,
    input::{ElementState, KeyEvent, MouseButton},
    popup_runtime::{
        PopupCommandProducer, PopupUpdate, PopupWindow,
        color_picker::ColorPickerPopup,
        text_input_context_menu::{TextInputContextMenuPopup, TextInputContextMenuPopupRequest},
    },
    text_input::{TextInputContextMenuAction, TextInputContextMenuState},
    widgets::PopupMenuInitialSelection,
};
use dpi::PhysicalPosition;

/// Logical width of the nested text context menu.
pub(crate) const TEXT_INPUT_CONTEXT_MENU_WIDTH: f64 = 188.0;

/// Popup state the portable engine needs.
pub(crate) struct State {
    /// Identifies the nested context menu's results among popup results.
    pub(crate) context_menu: PopupSourceId,
    // The nested context menu uses the same queue as its picker, without
    // retaining the consumer or creating a queue -> prepared-content -> queue
    // cycle.
    producer: PopupCommandProducer,
}

impl State {
    pub(crate) fn new(producer: PopupCommandProducer) -> Self {
        Self {
            context_menu: PopupSourceId::new(),
            producer,
        }
    }
}

impl ColorPickerPopup {
    /// A secondary press: open the context menu for the field under it.
    pub(crate) fn interpret_context_press(
        &mut self,
        _state: ElementState,
        _button: MouseButton,
        _click_settings: ClickSettings,
    ) -> PopupUpdate {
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

        self.publish_context_menu(window_id, request)
    }

    /// The keyboard menu shortcut opens the focused field's context menu
    /// below it. None for any other key.
    pub(crate) fn open_keyboard_context_menu(&mut self, event: &KeyEvent) -> Option<PopupUpdate> {
        if !self.inputs.context_menu_requested(event) {
            return None;
        }

        self.open_focused_context_menu()
    }

    pub(crate) fn open_focused_context_menu(&mut self) -> Option<PopupUpdate> {
        let Some((index, state)) = self.inputs.focused_context_menu() else {
            return Some(PopupUpdate::none());
        };

        let Some(window) = self.window_id else {
            return Some(PopupUpdate::none());
        };

        let rect = self.geometry().input_rect(
            index,
            self.request.logical_width as f32,
            self.popup_height() as f32,
        );

        let Some(mut request) =
            self.context_menu_popup_request(state, Point::new(rect.left, rect.bottom))
        else {
            return Some(PopupUpdate::none());
        };

        request.initial_selection = PopupMenuInitialSelection::FirstSelectable;
        Some(self.publish_context_menu(window, request))
    }

    pub(crate) fn apply_editing_result(&mut self, result: &PopupResult) -> PopupUpdate {
        let Some(PopupValue::TextInput(action)) = result.for_source(&self.editing.context_menu)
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
        })
    }

    pub(crate) fn publish_context_menu(
        &mut self,
        window_id: WindowId,
        request: TextInputContextMenuPopupRequest,
    ) -> PopupUpdate {
        if let Err(error) =
            self.editing
                .producer
                .request_popup_open(PopupWindow::text_input_context_menu(
                    self.editing.context_menu.clone(),
                    window_id,
                    TextInputContextMenuPopup::new(request),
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
}
