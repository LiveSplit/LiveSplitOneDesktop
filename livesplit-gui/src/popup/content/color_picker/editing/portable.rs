//! The channel fields' custom context menu.

use crate::{
    ClickSettings, PopupResult, PopupSourceId, PopupValue, WindowId, diagnostics,
    interaction::events::{ElementState, KeyEvent, MouseButton},
    popup::{
        PopupCommandProducer, PopupUpdate, PopupWindow,
        content::{
            color_picker::ColorPickerPopup, text_input_context_menu::TextInputContextMenuPopup,
        },
    },
    text::editor::TextInputContextMenuAction,
    widgets::{ContextMenuTrigger, overlays::text_menu::TextInputContextMenuPopupRequest},
};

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
        let menu_state = self
            .inputs
            .borrow_mut()
            .prepare_context_menu(self.cursor_position);
        let Some(menu_state) = menu_state else {
            return PopupUpdate::none();
        };

        let Some(window_id) = self.window_id else {
            return PopupUpdate::none();
        };

        let request = TextInputContextMenuPopupRequest::new(
            menu_state,
            ContextMenuTrigger::Pointer(self.cursor_position),
            self.window_screen_position,
            self.window_scale_factor,
        );
        self.publish_context_menu(window_id, request)
    }

    /// The keyboard menu shortcut opens the focused field's context menu
    /// at its caret. None for any other key.
    pub(crate) fn open_keyboard_context_menu(&mut self, event: &KeyEvent) -> Option<PopupUpdate> {
        if !self.inputs.borrow().context_menu_requested(event) {
            return None;
        }

        self.open_focused_context_menu()
    }

    pub(crate) fn open_focused_context_menu(&mut self) -> Option<PopupUpdate> {
        let Some(index) = self.inputs.borrow().focused() else {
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
        let Some((state, position)) = self.inputs.borrow_mut().focused_context_menu(rect) else {
            return Some(PopupUpdate::none());
        };

        let request = TextInputContextMenuPopupRequest::new(
            state,
            ContextMenuTrigger::Focus(position),
            self.window_screen_position,
            self.window_scale_factor,
        );
        Some(self.publish_context_menu(window, request))
    }

    pub(crate) fn apply_editing_result(&mut self, result: &PopupResult) -> PopupUpdate {
        let Some(PopupValue::TextInput(action)) = result.for_source(&self.editing.context_menu)
        else {
            return PopupUpdate::none();
        };

        self.preserve_selection_on_next_blur = false;

        let action_changed = self.inputs.borrow_mut().apply_context_menu_action(action);

        if action != TextInputContextMenuAction::Copy && action_changed {
            self.apply_text_input_state()
        } else if action_changed {
            PopupUpdate::redraw_popup()
        } else {
            PopupUpdate::none()
        }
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
