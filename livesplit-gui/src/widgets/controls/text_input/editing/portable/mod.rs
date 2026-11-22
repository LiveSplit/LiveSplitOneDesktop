//! The widget side of this crate's own editing engine.
//!
//! Presses, drags, keys, IME events and edit commands go to the controller,
//! which hit-tests them against the retained layouts and edits the model. A
//! secondary press or the keyboard menu shortcut opens the custom context
//! menu, whose result comes back as a popup result for this field.

mod context_menu;

use crate::{
    ClickSettings, PopupResult, PopupSourceId, PopupValue, Window,
    graphics::{Point, Rect},
    interaction::events::{ElementState, Ime, KeyEvent, MouseButton},
    popup_runtime::text_input_context_menu::TextInputContextMenuPopupRequest,
    text::editor::{EditCommand, KillBuffer},
    widgets::{
        ContextMenuTrigger, Update,
        controls::text_input::{TextInput, TextInputChrome, pointer_geometry},
    },
};
use std::{ops::ControlFlow, slice};

/// Widget state the portable engine needs.
pub(crate) struct State {
    /// Identifies this field's context-menu results among popup results.
    pub(crate) context_menu: PopupSourceId,
}

impl State {
    pub(crate) fn new() -> Self {
        Self {
            context_menu: PopupSourceId::new(),
        }
    }
}

impl<T: TextInputChrome> TextInput<T> {
    /// Continue a drag selection.
    pub(crate) fn interpret_cursor_moved(&mut self, position: Point) -> bool {
        let layouts = pointer_geometry(&self.layouts, self.painted_rect, self.rect);
        self.model.with_field_mut(|field| {
            self.controller
                .handle_cursor_moved(slice::from_mut(field), layouts, position)
        })
    }

    /// A secondary press: focus the field under it, place the caret unless
    /// the press is in the selection, and open the context menu there.
    pub(crate) fn interpret_context_press<Message>(
        &mut self,
        _state: ElementState,
        _button: MouseButton,
        window: &Window,
    ) -> ControlFlow<Update<Message>, bool> {
        if !self
            .pointer_layouts()
            .iter()
            .any(|layout| layout.contains(self.cursor_position))
        {
            return ControlFlow::Break(Update::none());
        }

        let layouts = pointer_geometry(&self.layouts, self.painted_rect, self.rect);
        let menu_state = self.model.with_field_mut(|field| {
            self.controller.prepare_context_menu(
                slice::from_mut(field),
                layouts,
                self.cursor_position,
            )
        });

        let Some(menu_state) = menu_state else {
            return ControlFlow::Break(Update::none());
        };

        let request = TextInputContextMenuPopupRequest::new(
            menu_state,
            ContextMenuTrigger::Pointer(self.cursor_position),
            window.surface_screen_position(),
            window.scale_factor(),
        );

        ControlFlow::Break(Update::redraw_if(
            self.publish_context_menu(window, request),
        ))
    }

    /// A primary press places the caret, counts clicks for word and line
    /// selection, and starts a drag.
    pub(crate) fn interpret_press(
        &mut self,
        state: ElementState,
        button: MouseButton,
        click_settings: ClickSettings,
    ) -> bool {
        let layouts = pointer_geometry(&self.layouts, self.painted_rect, self.rect);
        self.model.with_field_mut(|field| {
            self.controller.handle_mouse_input(
                slice::from_mut(field),
                layouts,
                state,
                button,
                click_settings,
            )
        })
    }

    pub(crate) fn interpret_key(&mut self, event: &KeyEvent) -> bool {
        self.model.with_field_mut(|field| {
            self.controller
                .handle_keyboard_input(slice::from_mut(field), &self.layouts, event)
        })
    }

    pub(crate) fn interpret_ime(&mut self, event: Ime) -> bool {
        self.model.with_field_mut(|field| {
            self.controller
                .handle_ime_event(slice::from_mut(field), event)
        })
    }

    /// An edit command the suggestions did not consume: it edits the text.
    /// Kills and yanks use the session's shared kill buffer, which
    /// `kill_buffer` replaces where the command came with one.
    pub(crate) fn apply_text_command(
        &mut self,
        command: EditCommand,
        viewport: Option<Rect>,
        kill_buffer: Option<&KillBuffer>,
    ) -> bool {
        if let Some(kill_buffer) = kill_buffer {
            self.controller.set_kill_buffer(kill_buffer.clone());
        }

        self.model.with_field_mut(|field| {
            self.controller.apply_edit_command_with_viewport(
                slice::from_mut(field),
                &self.layouts,
                command,
                viewport,
            )
        })
    }

    /// The result of this field's context menu. None for any other popup.
    pub(crate) fn apply_editing_result(&mut self, result: &PopupResult) -> Option<bool> {
        let Some(PopupValue::TextInput(action)) = result.for_source(&self.editing.context_menu)
        else {
            return None;
        };

        Some(self.apply_context_menu_action(action))
    }

    pub(crate) fn share_kill_buffer(&mut self, buffer: KillBuffer) {
        self.controller.set_kill_buffer(buffer);
    }
}
