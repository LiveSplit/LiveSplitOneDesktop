//! Text-field input dispatch, including existing composite action ordering.
//!
//! This owns editing and popup input policy, not Widget layout/accessibility or
//! native focus. Callers keep model borrows short and merge the returned update
//! with adornment effects even when an editor-specific path returns early.

use crate::{
    ClickSettings, PopupValue,
    platform::input,
    text_input::{EditCommand, Movement},
    widgets::{
        Event, ScrollRequest, Update,
        text_input::{TextInput, TextInputChrome},
    },
};
use skia_safe::{Point, Rect};
use std::{ops::ControlFlow, slice};
use winit::{
    event::{ElementState, KeyEvent, MouseButton},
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
                    self.clear_focus_state()
                };

                Update::redraw_if(changed)
            }
            Event::SelectionActive(active) => {
                let changed = self.selection_active != active;
                self.selection_active = active;
                Update::redraw_if(changed)
            }
            Event::WindowFocused(focused) => {
                if !focused {
                    self.pending_suggestions = None;
                }

                let was_active = self.window_active;
                self.window_active = focused;
                self.controller.cancel_pointer_gesture();
                self.preserve_selection_on_next_blur = false;

                // A suggestion menu or native text-service panel can become
                // key while this field remains its insertion client. The popup
                // hierarchy owns dismissal when focus leaves the whole group;
                // closing here would dismiss a menu as soon as it activates.
                // Explicit logical blur still ends the field and its popup.
                let has_focus = self.controller.focused_field().is_some();
                Update::redraw_if(has_focus && was_active != focused)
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
                viewport,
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
                    let page = matches!(
                        command,
                        EditCommand::Move {
                            movement: Movement::PageUp | Movement::PageDown,
                            ..
                        }
                    );

                    let before = if page {
                        self.model
                            .with_field_mut(|field| self.layouts.first()?.caret_rect(&field.input))
                    } else {
                        None
                    };
                    let changed = self.handle_field_edit(command, repeat, viewport);
                    let mut update = Update::redraw_if(changed);

                    if changed && page {
                        update.scroll_request = self.model.with_field_mut(|field| {
                            let layout = self.layouts.first()?;
                            let rect = layout.caret_rect(&field.input)?;
                            // Match the actual shaped-line movement, including
                            // short lines and endpoint clamping, rather than
                            // accumulating a fractional line on every page.
                            let delta =
                                if field.input.is_multiline() && !field.input.is_secret_masked() {
                                    rect.top - before?.top
                                } else {
                                    0.0
                                };

                            Some(ScrollRequest::ByAndReveal { delta, rect })
                        });
                    }

                    update
                }
            }
            Event::Ime(event) => {
                let changed = self.model.with_field_mut(|field| {
                    self.controller
                        .handle_ime_event(slice::from_mut(field), event)
                });

                Update::redraw_if(self.finish_field_edit(changed))
            }
            Event::Frame { .. }
            | Event::PresentNativeSwitches(_)
            | Event::NativeSwitchActivated(_) => Update::none(),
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

        if input::context_menu_mouse_requested(state, button) {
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
        if let Some(command) = self.controller.edit_command_for_key(event) {
            if self.handle_suggestion_command(command) || self.accept_suggestion_navigation(command)
            {
                return ControlFlow::Break(Update::redraw());
            }

            if command == EditCommand::Cancel
                && !event.repeat
                && self.dismiss_current_inline_suggestion()
            {
                return ControlFlow::Break(Update::redraw());
            }

            if let EditCommand::NextField { backwards } = command {
                if !backwards && !event.repeat && self.autocomplete_current_input() {
                    return ControlFlow::Break(Update::redraw());
                }

                return ControlFlow::Break(Update::none());
            }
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
    fn handle_field_edit(
        &mut self,
        command: EditCommand,
        repeat: bool,
        viewport: Option<Rect>,
    ) -> bool {
        if self.handle_suggestion_command(command) {
            return true;
        }

        if command == EditCommand::Cancel && !repeat && self.dismiss_current_inline_suggestion() {
            return true;
        }

        if matches!(command, EditCommand::NextField { .. }) {
            return matches!(command, EditCommand::NextField { backwards: false })
                && !repeat
                && self.autocomplete_current_input();
        }

        if self.accept_suggestion_navigation(command) {
            return true;
        }

        let changed = self.model.with_field_mut(|field| {
            self.controller.apply_edit_command_with_viewport(
                slice::from_mut(field),
                &self.layouts,
                command,
                viewport,
            )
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
