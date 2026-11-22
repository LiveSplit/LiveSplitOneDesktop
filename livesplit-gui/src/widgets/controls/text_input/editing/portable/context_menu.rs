//! Private context-menu request and action helpers for the parent text widget.
//!
//! Owns popup geometry and synchronous editing-command application. The widget
//! receives commands by source identity; native focus and popup closure belong to
//! the runner. Preserve the model's selection across the native menu handoff and
//! keep controller/model borrows within the input callback.

use crate::{
    Window, diagnostics,
    popup_runtime::{
        PopupWindow,
        text_input_context_menu::{TextInputContextMenuPopup, TextInputContextMenuPopupRequest},
    },
    text::editor::TextInputContextMenuAction,
    widgets::{
        ContextMenuTrigger,
        controls::text_input::{TextInput, TextInputChrome},
    },
};
use std::slice;

impl<T> TextInput<T>
where
    T: TextInputChrome,
{
    /// Keep an unavailable focused menu distinct from a rejected popup request:
    /// only the latter completes the normal input path's chrome redraw merge.
    pub(crate) fn open_keyboard_context_menu(&mut self, window: &Window) -> Option<bool> {
        let (state, position) = self.model.with_field_mut(|field| {
            self.controller
                .keyboard_context_menu(slice::from_ref(field), &self.layouts, self.rect)
        })?;

        let request = TextInputContextMenuPopupRequest::new(
            state,
            ContextMenuTrigger::Focus(position),
            window.surface_screen_position(),
            window.scale_factor(),
        );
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

    pub(crate) fn publish_context_menu(
        &mut self,
        window: &Window,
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
