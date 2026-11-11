//! Private context-menu request and action helpers for the parent text widget.
//!
//! Owns popup geometry and synchronous editing-command application. The widget
//! receives commands by source identity; native focus and popup closure belong to
//! the runner. Preserve the model's selection across the native menu handoff and
//! keep controller/model borrows within the input callback.

use crate::{
    diagnostics,
    graphics::Point,
    platform::popup::popup_window_handle,
    popup_runtime::{
        PopupWindow,
        text_input_context_menu::{TextInputContextMenuPopup, TextInputContextMenuPopupRequest},
    },
    text_input::{TextInputContextMenuAction, TextInputContextMenuState},
    widgets::{
        PopupMenuInitialSelection,
        text_input::{TextInput, TextInputChrome},
    },
    window_surface_screen_position,
};
use dpi::PhysicalPosition;
use std::slice;
use winit::window::Window;

const TEXT_INPUT_CONTEXT_MENU_WIDTH: f64 = 188.0;

impl<T> TextInput<T>
where
    T: TextInputChrome,
{
    /// Keep an unavailable focused menu distinct from a rejected popup request:
    /// only the latter completes the normal input path's chrome redraw merge.
    pub(crate) fn open_keyboard_context_menu(&mut self, window: &dyn Window) -> Option<bool> {
        let state = self.model.with_field_mut(|field| {
            self.controller
                .focused_context_menu_state(slice::from_ref(field))
        })?;

        let mut request = self.context_menu_popup_request(
            window,
            state,
            Point::new(self.rect.left, self.rect.bottom),
        )?;

        request.initial_selection = PopupMenuInitialSelection::FirstSelectable;
        Some(self.publish_context_menu(window, request))
    }

    pub(crate) fn apply_context_menu_action(&mut self, action: TextInputContextMenuAction) -> bool {
        self.preserve_selection_on_next_blur = false;

        self.model.with_field_mut(|field| {
            self.controller
                .set_focused_field(slice::from_mut(field), Some(0));
            self.controller
                .apply_context_menu_action(slice::from_mut(field), action)
        })
    }

    pub(crate) fn context_menu_popup_request(
        &self,
        window: &dyn Window,
        state: TextInputContextMenuState,
        logical_position: Point,
    ) -> Option<TextInputContextMenuPopupRequest> {
        let inner_position = window_surface_screen_position(window);
        let scale_factor = window.scale_factor();

        Some(TextInputContextMenuPopupRequest {
            state,
            initial_selection: PopupMenuInitialSelection::None,
            logical_position,
            screen_position: PhysicalPosition::new(
                inner_position.x + (logical_position.x as f64 * scale_factor).round() as i32,
                inner_position.y + (logical_position.y as f64 * scale_factor).round() as i32,
            ),
            logical_width: TEXT_INPUT_CONTEXT_MENU_WIDTH,
            native_owner: popup_window_handle(window),
        })
    }

    pub(crate) fn publish_context_menu(
        &mut self,
        window: &dyn Window,
        request: TextInputContextMenuPopupRequest,
    ) -> bool {
        if let Err(error) = self
            .popups
            .request_popup_open(PopupWindow::text_input_context_menu(
                self.editing.context_menu.clone(),
                window.id(),
                TextInputContextMenuPopup::new(request),
            ))
        {
            diagnostics::report(format_args!(
                "Failed to request text-input context menu: {error}"
            ));
            return false;
        }

        self.preserve_selection_on_next_blur = true;
        true
    }
}
