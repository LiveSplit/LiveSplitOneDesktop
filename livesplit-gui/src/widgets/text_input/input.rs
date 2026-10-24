//! Text-field input dispatch, including existing composite action ordering.
//!
//! This owns editing and popup input policy, not Widget layout/accessibility or
//! native focus. Callers keep model borrows short and merge the returned update
//! with adornment effects even when an editor-specific path returns early.

use crate::{
    ClickSettings, PopupValue,
    text_input::EditCommand,
    widgets::{
        Event, Update,
        text_input::{TextInput, TextInputChrome},
    },
};
use skia_safe::Point;
use std::{ops::ControlFlow, slice};
use winit::{
    event::{ElementState, KeyEvent, MouseButton},
    keyboard::{Key, NamedKey},
    window::Window,
};

impl<T: TextInputChrome> TextInput<T> {
    pub(crate) fn handle_input_event<Message>(&mut self, event: Event<'_>) -> Update<Message> {
        let visibility_redraw = match self.handle_secret_visibility_event(&event) {
            ControlFlow::Break(()) => return Update::redraw(),
            ControlFlow::Continue(redraw) => redraw,
        };

        let mut update = match event {
            Event::PopupResult(result) => {
                let changed = if let Some(PopupValue::TextInput(action)) =
                    result.for_source(&self.context_menu_source_id)
                {
                    self.apply_context_menu_action(action)
                } else if let Some(PopupValue::Menu(action)) =
                    result.for_source(&self.suggestion_menu_source_id)
                {
                    self.apply_suggestion_action(action)
                } else {
                    false
                };

                Update::redraw_if(changed)
            }
            Event::Focused(focused) => {
                let changed = if focused {
                    false
                } else {
                    self.close_suggestion_menu() || self.clear_focus_state()
                };

                Update::redraw_if(changed)
            }
            Event::ModifiersChanged(modifiers) => {
                self.controller.handle_modifiers_changed(modifiers);
                Update::none()
            }
            Event::PointerPosition { position } => {
                self.cursor_position = position;
                self.controller.set_pointer_position(position);
                Update::none()
            }
            Event::CursorMoved { position, .. } => {
                self.cursor_position = position;
                let changed = self.model.with_field_mut(|field| {
                    self.controller.handle_cursor_moved(
                        slice::from_mut(field),
                        &self.layouts,
                        position,
                    )
                });
                Update::redraw_if(changed)
            }
            Event::CursorLeft => {
                self.cursor_position = Point::new(f32::NEG_INFINITY, f32::NEG_INFINITY);
                Update::none()
            }

            Event::MouseInput {
                state,
                button,
                position,
                window,
                click_settings,
            } => {
                match self.handle_field_mouse_input(state, button, position, window, click_settings)
                {
                    ControlFlow::Break(update) => return update,
                    ControlFlow::Continue(changed) => Update::redraw_if(changed),
                }
            }
            Event::MouseWheel { .. } => Update::none(),
            Event::ContextMenu { window } => {
                let Some(changed) = self.open_focused_context_menu(window) else {
                    return Update::none();
                };

                Update::redraw_if(changed)
            }
            Event::KeyboardInput(event) => match self.handle_field_key_input(event) {
                ControlFlow::Break(update) => return update,
                ControlFlow::Continue(changed) => Update::redraw_if(changed),
            },
            Event::Edit {
                command,
                repeat,
                kill_buffer,
            } => {
                self.controller.set_kill_buffer(kill_buffer.clone());

                // Scroll selectors belong to the containing viewport, not the
                // caret. Only the focused editor may publish one, and marked
                // text keeps ownership until the IME finishes composition.
                if let EditCommand::Scroll(target) = command {
                    if self.controller.focused_field().is_some()
                        && self
                            .model
                            .with_field_mut(|field| !field.input.has_active_preedit())
                    {
                        Update::scroll(target)
                    } else {
                        Update::none()
                    }
                } else {
                    Update::redraw_if(self.handle_field_edit(command, repeat))
                }
            }
            Event::Ime(event) => {
                let changed = self.model.with_field_mut(|field| {
                    self.controller
                        .handle_ime_event(slice::from_mut(field), event)
                });

                Update::redraw_if(self.finish_field_edit(changed))
            }
            Event::Frame { .. } => Update::none(),
        };

        update.needs_redraw |= visibility_redraw;

        update
    }

    // Popup activation and suggestion shortcuts return early: they deliberately
    // bypass the ordinary edit path's visibility-button redraw merge. Keeping
    // that distinction explicit also keeps model borrows out of popup callbacks.
    fn handle_field_mouse_input<Message>(
        &mut self,
        state: ElementState,
        button: MouseButton,
        position: Option<Point>,
        window: &dyn Window,
        click_settings: ClickSettings,
    ) -> ControlFlow<Update<Message>, bool> {
        if let Some(position) = position {
            self.cursor_position = position;
            self.controller.set_pointer_position(position);
        }

        if button == MouseButton::Right && state == ElementState::Pressed {
            if !self
                .layouts
                .iter()
                .any(|layout| layout.contains(self.cursor_position))
            {
                return ControlFlow::Break(Update::none());
            }

            let menu_state = self.model.with_field_mut(|field| {
                self.controller.prepare_context_menu(
                    slice::from_mut(field),
                    &self.layouts,
                    self.cursor_position,
                )
            });

            let Some(menu_state) = menu_state else {
                return ControlFlow::Break(Update::none());
            };

            let Some(request) =
                self.context_menu_popup_request(window, menu_state, self.cursor_position)
            else {
                return ControlFlow::Break(Update::none());
            };

            return ControlFlow::Break(Update::redraw_if(
                self.publish_context_menu(window, request),
            ));
        }

        let clicked_suggestion_button = state == ElementState::Pressed
            && button == MouseButton::Left
            && self
                .layouts
                .iter()
                .any(|layout| layout.suggestion_button_hit_test(self.cursor_position));

        if clicked_suggestion_button {
            let changed = self.model.with_field_mut(|field| {
                let was_focused = self.controller.focused_field().is_some();
                self.controller
                    .set_focused_field(slice::from_mut(field), Some(0));
                !was_focused
            });
            let opened = self.open_suggestion_menu(window);
            return ControlFlow::Break(Update::redraw_if(changed || opened));
        }

        let changed = self.model.with_field_mut(|field| {
            if state == ElementState::Pressed
                && button == MouseButton::Left
                && self
                    .layouts
                    .iter()
                    .find_map(|layout| layout.spin_hit_test(self.cursor_position))
                    .is_some()
            {
                let direction = self
                    .layouts
                    .iter()
                    .find_map(|layout| layout.spin_hit_test(self.cursor_position))
                    .expect("spin hit should still be present");
                self.controller
                    .set_focused_field(slice::from_mut(field), Some(0));
                return field.data.apply_spin(&mut field.input, direction);
            }

            self.controller.handle_mouse_input(
                slice::from_mut(field),
                &self.layouts,
                state,
                button,
                click_settings,
            )
        });
        ControlFlow::Continue(changed)
    }

    fn handle_field_key_input<Message>(
        &mut self,
        event: &KeyEvent,
    ) -> ControlFlow<Update<Message>, bool> {
        if event.state == ElementState::Pressed
            && matches!(event.logical_key.as_ref(), Key::Named(NamedKey::Escape))
            && !event.repeat
            && self.dismiss_current_inline_suggestion()
        {
            return ControlFlow::Break(Update::redraw());
        }

        if event.state == ElementState::Pressed
            && matches!(event.logical_key.as_ref(), Key::Named(NamedKey::Tab))
        {
            if !event.repeat && self.autocomplete_current_input() {
                return ControlFlow::Break(Update::redraw());
            }

            return ControlFlow::Break(Update::none());
        }

        let changed = self.model.with_field_mut(|field| {
            self.controller
                .handle_keyboard_input(slice::from_mut(field), &self.layouts, event)
        });

        ControlFlow::Continue(self.finish_field_edit(changed))
    }

    /// Native interpretation shares editing effects with raw input, but never
    /// reclassifies the original key. In particular, a remapped Tab still gets
    /// suggestion completion before the enclosing container traverses focus.
    fn handle_field_edit(&mut self, command: EditCommand, repeat: bool) -> bool {
        if command == EditCommand::Cancel && !repeat && self.dismiss_current_inline_suggestion() {
            return true;
        }

        if matches!(command, EditCommand::NextField { .. }) {
            return !repeat && self.autocomplete_current_input();
        }

        let changed = self.model.with_field_mut(|field| {
            self.controller
                .apply_edit_command(slice::from_mut(field), &self.layouts, command)
        });

        self.finish_field_edit(changed)
    }

    /// Keyboard, interpreted and IME edits invalidate the same suggestion state.
    /// Call after releasing the field borrow: closing a popup can publish effects
    /// to its originating queue. A changed edit already requires a redraw even
    /// when closing its suggestion menu has no further visible effect.
    fn finish_field_edit(&mut self, changed: bool) -> bool {
        if changed {
            self.sync_dismissed_inline_suggestion();
            self.close_suggestion_menu();
        }

        changed
    }
}
