//! The widget side of native text editing.
//!
//! The field's native view interprets every press on its body (caret
//! placement, click counting, drag selection, its own context menu), every key
//! while it holds the editing lease, and every input method. The widget only
//! moves logical focus on a press, so that the lease attaches to this field,
//! and applies the focus traversal the view hands back. Without a lease (for
//! example while a modal dialog blocks the window) keys and input methods
//! reach the widget, which then has nothing to edit with.

use crate::{
    ClickSettings, PopupResult, Window,
    graphics::{Point, Rect},
    interaction::events::{ElementState, Ime, KeyEvent, MouseButton},
    text::editor::{EditCommand, KillBuffer},
    widgets::{
        Update,
        controls::text_input::{TextInput, TextInputChrome, pointer_geometry},
    },
};
use std::{ops::ControlFlow, slice};

/// Native editing keeps no widget state.
pub(crate) struct State;

impl State {
    pub(crate) fn new() -> Self {
        Self
    }
}

impl<T: TextInputChrome> TextInput<T> {
    /// The native view tracks its own drags.
    pub(crate) fn interpret_cursor_moved(&mut self, position: Point) -> bool {
        self.controller.set_pointer_position(position);
        false
    }

    /// A secondary press: the native view shows the platform's own text menu
    /// for it, so the field only takes focus for the menu's actions to reach
    /// its editor.
    pub(crate) fn interpret_context_press<Message>(
        &mut self,
        state: ElementState,
        button: MouseButton,
        _window: &Window,
    ) -> ControlFlow<Update<Message>, bool> {
        ControlFlow::Continue(self.focus_with_pointer(state, button))
    }

    /// A primary press: the native view places the caret and tracks the
    /// selection right after it, so the field only takes focus.
    pub(crate) fn interpret_press(
        &mut self,
        state: ElementState,
        button: MouseButton,
        _click_settings: ClickSettings,
    ) -> bool {
        self.focus_with_pointer(state, button)
    }

    pub(crate) fn interpret_key(&mut self, _event: &KeyEvent) -> bool {
        false
    }

    pub(crate) fn interpret_ime(&mut self, _event: Ime) -> bool {
        false
    }

    /// A command the native view handed back and the suggestions did not
    /// consume: only focus traversal is left.
    pub(crate) fn apply_text_command(
        &mut self,
        command: EditCommand,
        _viewport: Option<Rect>,
        _kill_buffer: Option<&KillBuffer>,
    ) -> bool {
        self.model.with_field_mut(|field| {
            self.controller
                .apply_widget_command(slice::from_mut(field), command)
        })
    }

    /// The platform's text menu needs no keyboard opening from the widget.
    pub(crate) fn open_keyboard_context_menu(&mut self, _window: &Window) -> Option<bool> {
        None
    }

    /// No popup of this field's own edits its text.
    pub(crate) fn apply_editing_result(&mut self, _result: &PopupResult) -> Option<bool> {
        None
    }

    /// The platform's text system keeps its own kill ring.
    pub(crate) fn share_kill_buffer(&mut self, _buffer: KillBuffer) {}

    fn focus_with_pointer(&mut self, state: ElementState, button: MouseButton) -> bool {
        let layouts = pointer_geometry(&self.layouts, self.painted_rect, self.rect);
        self.model.with_field_mut(|field| {
            self.controller
                .focus_with_pointer(slice::from_mut(field), layouts, state, button)
        })
    }
}
