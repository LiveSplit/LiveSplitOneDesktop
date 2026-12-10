//! Text-field input dispatch, including existing composite action ordering.
//!
//! This owns editing and popup input policy, not Widget layout/accessibility or
//! native focus. Callers keep model borrows short and merge the returned update
//! with adornment effects even when an editor-specific path returns early.

use crate::{
    ClickSettings, PopupValue, Window,
    graphics::{Point, Rect},
    interaction::{
        bindings,
        events::{ElementState, KeyEvent, MouseButton},
    },
    text::editor::{EditCommand, FieldPointer, KillBuffer, Movement},
    widgets::{
        Event, ScrollRequest, Update,
        controls::text_input::{TextInput, TextInputChrome, pointer_geometry},
    },
};
use std::{ops::ControlFlow, slice};

impl<T: TextInputChrome> TextInput<T> {
    pub(crate) fn handle_input_event<Message>(&mut self, event: Event<'_>) -> Update<Message> {
        let visibility_redraw = match self.handle_trailing_button_event(&event) {
            ControlFlow::Break(update) => return update,
            ControlFlow::Continue(redraw) => redraw,
        };

        let mut update = match event {
            Event::TextDrop(drop) => {
                let layouts = pointer_geometry(&self.layouts, self.painted_rect, self.rect);
                let changed = self.model.with_field_mut(|field| {
                    self.controller
                        .text_drop(slice::from_mut(field), layouts, self.viewport, drop)
                });
                Update::redraw_if(self.finish_field_edit(changed))
            }
            Event::TextMoved(origin) => {
                let changed = self.model.with_field_mut(|field| {
                    self.controller
                        .finish_text_move(slice::from_mut(field), origin)
                });
                Update::redraw_if(self.finish_field_edit(changed))
            }
            Event::PresentNativeText(frame) => {
                self.collect_native_text(frame);
                Update::none()
            }
            Event::NativeText(edit) => {
                let changed = self.project_native_value(edit);
                Update::redraw_if(self.finish_field_edit(changed))
            }
            Event::PopupResult(result) => {
                let changed = if let Some(changed) = self.apply_editing_result(result) {
                    changed
                } else if let Some(PopupValue::Suggestion(index) | PopupValue::Menu(index)) =
                    result.for_source(&self.suggestion_popup.source)
                {
                    // Plain suggestions open as a list that reports the
                    // accepted index. Suggestions with descriptions open as a
                    // menu so each row keeps its tooltip, and that menu
                    // reports the same index as a menu action.
                    self.apply_suggestion_action(index)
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
                    self.suggestion_click.cancel();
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
            Event::CursorMoved { position, window } => {
                self.cursor_position = position;
                Update::redraw_if(self.field_pointer(FieldPointer::Move(position), window))
            }
            Event::CursorLeft => {
                self.cursor_position = Point::new(f32::NEG_INFINITY, f32::NEG_INFINITY);
                self.suggestion_click.cancel();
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
                let Some(changed) = self.open_keyboard_context_menu(window) else {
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
                    self.handle_edit(command, repeat, viewport, Some(kill_buffer))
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
            | Event::Scroll { .. }
            | Event::PresentNativeSwitches(_)
            | Event::NativeSwitchActivated(_)
            | Event::FileDrop(_)
            | Event::Navigate(_)
            | Event::InspectLabel(_) => Update::none(),
        };

        update.needs_redraw |= visibility_redraw;

        update
    }

    fn field_pointer(&mut self, event: FieldPointer, window: &Window) -> bool {
        let layouts = pointer_geometry(&self.layouts, self.painted_rect, self.rect);
        self.model.with_field_mut(|field| {
            self.controller.handle_pointer(
                slice::from_mut(field),
                layouts,
                event,
                window.text_drag_source(),
                self.viewport,
            )
        })
    }

    // Popup activation and suggestion shortcuts return early: they deliberately
    // bypass the ordinary edit path's visibility-button redraw merge. Keeping
    // that distinction explicit also keeps model borrows out of popup callbacks.
    fn handle_field_mouse_input<Message>(
        &mut self,
        state: ElementState,
        button: MouseButton,
        position: Option<Point>,
        window: &Window,
        click_settings: ClickSettings,
    ) -> ControlFlow<Update<Message>, bool> {
        if let Some(position) = position {
            self.cursor_position = position;
            self.controller.set_pointer_position(position);
        }

        // Retry handles its press before the text body. A press on passive
        // progress should leave the caret alone, including during a refresh.
        if state == ElementState::Pressed
            && self
                .pointer_layouts()
                .iter()
                .any(|layout| layout.status_hit_test(self.cursor_position))
        {
            return ControlFlow::Break(Update::none());
        }

        if bindings::context_menu_mouse_requested(state, button) {
            return self.interpret_context_press(state, button, window);
        }

        if button == MouseButton::Left {
            let hit = self
                .pointer_layouts()
                .iter()
                .any(|layout| layout.suggestion_button_hit_test(self.cursor_position));
            let click = self.suggestion_click.input(state, hit.then_some(()));
            match state {
                ElementState::Pressed if hit => {
                    // The data-list indicator belongs to the text field.
                    // Focus the field and wait until the click completes
                    // over the indicator, as in Chromium.
                    let changed = self.model.with_field_mut(|field| {
                        let was_focused = self.controller.focused_field().is_some();
                        self.controller
                            .set_focused_field(slice::from_mut(field), Some(0));
                        !was_focused
                    });
                    return ControlFlow::Break(Update::redraw_if(changed));
                }
                ElementState::Released if click.was_pressed => {
                    // This press never reached the text body, so consume its
                    // release even when the pointer ended over the text.
                    return ControlFlow::Break(Update::redraw_if(
                        click.activation.is_some() && self.open_suggestion_menu(window),
                    ));
                }
                _ => {}
            }
        }

        let layouts = pointer_geometry(&self.layouts, self.painted_rect, self.rect);
        let spun = self.model.with_field_mut(|field| {
            if state != ElementState::Pressed || button != MouseButton::Left {
                return None;
            }

            let direction = layouts
                .iter()
                .find_map(|layout| layout.spin_hit_test(self.cursor_position))?;
            self.controller
                .set_focused_field(slice::from_mut(field), Some(0));
            Some(field.data.apply_spin(&mut field.input, direction))
        });
        if let Some(changed) = spun {
            return ControlFlow::Continue(changed);
        }

        ControlFlow::Continue(self.field_pointer(
            FieldPointer::Button {
                position: self.cursor_position,
                state,
                button,
                clicks: click_settings,
            },
            window,
        ))
    }

    /// An editing command for the focused field. Page movement also asks the
    /// nearest viewport to keep the caret where it was in view, scrolling by
    /// the distance the caret moved; `viewport` is the visible area pages are
    /// measured in. `kill_buffer` replaces the field's shared kill buffer for
    /// this and later kills and yanks; None keeps the one it has.
    fn handle_edit<Message>(
        &mut self,
        command: EditCommand,
        repeat: bool,
        viewport: Option<Rect>,
        kill_buffer: Option<&KillBuffer>,
    ) -> Update<Message> {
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
        let changed = self.handle_field_edit(command, repeat, viewport, kill_buffer);
        let mut update = Update::redraw_if(changed);

        if changed && page {
            update.scroll_request = self.model.with_field_mut(|field| {
                let layout = self.layouts.first()?;
                let rect = layout.caret_rect(&field.input)?;
                // Match the actual shaped-line movement, including
                // short lines and endpoint clamping, rather than
                // accumulating a fractional line on every page.
                let delta = if field.input.is_multiline() && !field.input.is_secret_masked() {
                    rect.top - before?.top
                } else {
                    0.0
                };

                Some(ScrollRequest::ByAndReveal { delta, rect })
            });
        }

        update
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

            // Windows and Linux deliver the Page keys as raw key presses rather
            // than interpreted commands. They need what the command path has:
            // the visible area to measure a page in, which the containers
            // publish with every frame (`set_viewport`), and the request that
            // keeps the caret in view. The field keeps its own kill buffer:
            // page movement uses none, and kills after it must still reach
            // the shared one.
            if let EditCommand::Move {
                movement: Movement::PageUp | Movement::PageDown,
                ..
            } = command
            {
                let viewport = self.viewport;
                return ControlFlow::Break(self.handle_edit(command, event.repeat, viewport, None));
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
        kill_buffer: Option<&KillBuffer>,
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

        let changed = self.apply_text_command(command, viewport, kill_buffer);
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
