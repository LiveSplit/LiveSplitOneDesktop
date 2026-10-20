//! Text-field input dispatch, including existing composite action ordering.
//!
//! This owns editing and popup input policy, not Widget layout/accessibility or
//! native focus. Callers keep model borrows short and merge the returned update
//! with adornment effects even when an editor-specific path returns early.

use crate::{
    PopupValue,
    widgets::{
        Event, PopupMenuInitialSelection, Update, Widget,
        text_input::{TextInput, TextInputChrome},
    },
};
use skia_safe::{Contains, Point};
use std::{mem, slice};
use winit::{
    event::{ElementState, MouseButton},
    keyboard::{Key, NamedKey},
};

impl<T: TextInputChrome> TextInput<T> {
    pub(crate) fn handle_input_event<Message>(&mut self, event: Event<'_>) -> Update<Message> {
        let mut visibility_redraw = false;

        if let Some(toggle) = self.secret_visibility.as_mut() {
            let button_focused = toggle.button.has_focus();
            let consume = match &event {
                Event::MouseInput {
                    state,
                    button: MouseButton::Left,
                    position,
                    ..
                } => {
                    let hit = position.is_some_and(|position| toggle.rect.contains(position));

                    if *state == ElementState::Pressed {
                        toggle.pointer_pressed = hit;
                        hit
                    } else {
                        mem::take(&mut toggle.pointer_pressed)
                    }
                }

                Event::KeyboardInput(_) | Event::ContextMenu { .. } | Event::Ime(_) => {
                    button_focused
                }
                _ => false,
            };

            let button_update = if matches!(event, Event::MouseInput { button, .. } if button != MouseButton::Left)
            {
                Update::none()
            } else {
                toggle.button.handle_event(event.clone())
            };
            visibility_redraw = button_update.needs_redraw;

            if consume {
                if let Event::MouseInput { state, .. } = event {
                    // Pointer activation keeps typing in the input, matching
                    // inline editor controls without moving the caret to the
                    // end of the value or discarding its current selection.
                    // Clearing the button on press would also cancel its
                    // pressed state, preventing the release from clicking.
                    if state == ElementState::Released {
                        toggle.button.clear_focus();
                    }

                    self.model.with_field_mut(|field| {
                        self.controller
                            .set_focused_field(slice::from_mut(field), Some(0));
                    });
                }

                if button_update.message.is_some() {
                    self.toggle_secret_visibility();
                }

                return Update::redraw();
            }
        }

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
            } => {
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
                        return Update::none();
                    }

                    let menu_state = self.model.with_field_mut(|field| {
                        self.controller.prepare_context_menu(
                            slice::from_mut(field),
                            &self.layouts,
                            self.cursor_position,
                        )
                    });

                    let Some(menu_state) = menu_state else {
                        return Update::none();
                    };

                    let Some(request) =
                        self.context_menu_popup_request(window, menu_state, self.cursor_position)
                    else {
                        return Update::none();
                    };

                    return Update::redraw_if(self.publish_context_menu(window, request));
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
                    return Update::redraw_if(changed || opened);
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
                    )
                });
                Update::redraw_if(changed)
            }
            Event::MouseWheel(_) => Update::none(),
            Event::ContextMenu { window } => {
                let Some(state) = self.model.with_field_mut(|field| {
                    self.controller
                        .focused_context_menu_state(slice::from_ref(field))
                }) else {
                    return Update::none();
                };

                let Some(mut request) = self.context_menu_popup_request(
                    window,
                    state,
                    Point::new(self.rect.left, self.rect.bottom),
                ) else {
                    return Update::none();
                };

                request.initial_selection = PopupMenuInitialSelection::FirstSelectable;
                Update::redraw_if(self.publish_context_menu(window, request))
            }
            Event::KeyboardInput(event) => {
                if event.state == ElementState::Pressed
                    && matches!(event.logical_key.as_ref(), Key::Named(NamedKey::Escape))
                    && !event.repeat
                    && self.dismiss_current_inline_suggestion()
                {
                    return Update::redraw();
                }

                if event.state == ElementState::Pressed
                    && matches!(event.logical_key.as_ref(), Key::Named(NamedKey::Tab))
                {
                    if !event.repeat && self.autocomplete_current_input() {
                        return Update::redraw();
                    }

                    return Update::none();
                }

                let changed = self.model.with_field_mut(|field| {
                    self.controller.handle_keyboard_input(
                        slice::from_mut(field),
                        &self.layouts,
                        event,
                    )
                });

                if changed {
                    self.sync_dismissed_inline_suggestion();
                }

                let popup_changed = if changed {
                    self.close_suggestion_menu()
                } else {
                    false
                };

                Update::redraw_if(changed || popup_changed)
            }
            Event::Ime(event) => {
                let changed = self.model.with_field_mut(|field| {
                    self.controller
                        .handle_ime_event(slice::from_mut(field), event)
                });

                if changed {
                    self.sync_dismissed_inline_suggestion();
                }

                let popup_changed = if changed {
                    self.close_suggestion_menu()
                } else {
                    false
                };

                Update::redraw_if(changed || popup_changed)
            }
            Event::Frame { .. } => Update::none(),
        };

        update.needs_redraw |= visibility_redraw;

        update
    }
}
