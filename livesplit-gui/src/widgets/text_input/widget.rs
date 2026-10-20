//! Complete Widget interface implementation for the parent text-input state.
//!
//! Owns event routing, accessibility, focus traversal and layout/draw/IME/cursor
//! callbacks; parent helpers retain focus transitions and children implement the
//! existing suggestion/context-menu operations. Editing primitives belong to the
//! text-input subsystem and native-window lifetime belongs to the runner. Callers
//! supply localized chrome and keep callbacks on the UI thread. All short-circuits,
//! model borrows and redraw decisions stay within their input or paint responsibility.

use crate::{
    AccessibilityBuilder, FontContext, GuiResult, ImeCursorArea, PopupValue,
    accessibility::{is_accessible_rect, rect_to_accesskit},
    text_input::{TextInputProps, draw_text_input, measure_text_input_height},
    widgets::{
        Event, Measure, PopupMenuInitialSelection, Update, Widget,
        text_input::{
            SecretVisibilityToggle, TextInput, TextInputChrome, secret_visibility::BUTTON_WIDTH,
        },
    },
};
use accesskit::{Action, ActionData, ActionRequest, Node, NodeId, Role};
use skia_safe::{Canvas, Contains, Point, Rect};
use std::{mem, slice};
use winit::{
    cursor::CursorIcon,
    event::{ElementState, MouseButton},
    keyboard::{Key, NamedKey},
};

impl<T, Message> Widget<Message> for TextInput<T>
where
    T: TextInputChrome,
{
    fn handle_event(&mut self, event: Event<'_>) -> Update<Message> {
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

    fn append_accessibility(
        &self,
        builder: &mut AccessibilityBuilder,
        path: &mut Vec<usize>,
        nodes: &mut Vec<NodeId>,
    ) {
        if !is_accessible_rect(self.rect) {
            return;
        }

        let field = self.model.0.borrow();
        let mut node = Node::new(if field.input.is_secret_masked() {
            Role::PasswordInput
        } else if field.input.is_multiline() {
            Role::MultilineTextInput
        } else {
            Role::TextInput
        });
        node.set_bounds(rect_to_accesskit(self.rect));

        if !field.data.accessibility_label().is_empty() {
            node.set_label(field.data.accessibility_label());
        }

        if !field.data.placeholder().is_empty() {
            node.set_placeholder(field.data.placeholder());
        }
        // Hidden passwords are also masked for assistive technology. Revealing
        // explicitly switches to a normal text input, just like the web field.
        node.set_value(field.input.presentation_text(field.input.text()).as_ref());
        node.add_action(Action::Focus);
        node.add_action(Action::SetValue);
        node.add_action(Action::SetTextSelection);
        let node_id = builder.push_node(path, node, Vec::new());

        if self.controller.focused_field().is_some() {
            builder.set_focus(node_id);
        }

        nodes.push(node_id);

        if let Some(toggle) = self.secret_visibility.as_ref()
            && let Some(label) = field
                .data
                .secret_visibility_label(field.input.is_secret_visible())
            && is_accessible_rect(toggle.rect)
        {
            let mut node = Node::new(Role::Button);
            node.set_label(label);
            node.set_bounds(rect_to_accesskit(toggle.rect));
            node.add_action(Action::Click);
            node.add_action(Action::Focus);
            // The input retains its existing path; its inline button gets a
            // child path so accessibility actions cannot target the wrong one.
            path.push(0);
            let button_id = builder.push_node(path, node, Vec::new());
            path.pop();

            if toggle.button.has_focus() {
                builder.set_focus(button_id);
            }

            nodes.push(button_id);
        }
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> Update<Message> {
        if path == [0] && self.secret_visibility.is_some() {
            return match request.action {
                Action::Click => {
                    self.toggle_secret_visibility();
                    Update::redraw()
                }
                Action::Focus => Update::redraw_if(self.focus_visibility_button()),
                Action::Blur => Update::redraw_if(
                    self.secret_visibility
                        .as_mut()
                        .is_some_and(|toggle| toggle.button.clear_focus()),
                ),
                _ => Update::none(),
            };
        }

        if !path.is_empty() {
            return Update::none();
        }

        match (&request.action, &request.data) {
            (Action::Focus, _) => {
                if let Some(toggle) = self.secret_visibility.as_mut() {
                    toggle.button.clear_focus();
                }

                let changed = self.controller.focused_field().is_none();

                if changed {
                    self.model.with_field_mut(|field| {
                        self.controller
                            .set_focused_field(slice::from_mut(field), Some(0));
                    });
                }

                Update::redraw_if(changed)
            }
            (Action::Blur, _) => {
                let changed = self.controller.focused_field().is_some();

                if changed {
                    self.model.with_field_mut(|field| {
                        self.controller
                            .set_focused_field(slice::from_mut(field), None);
                    });
                }

                Update::redraw_if(changed)
            }
            (Action::SetValue, Some(ActionData::Value(value))) => {
                self.model.with_field_mut(|field| {
                    field.input.select_all();
                    field.input.replace_selection(value.as_ref());
                });
                Update::redraw()
            }
            (Action::SetTextSelection, Some(ActionData::SetTextSelection(selection))) => {
                self.model.with_field_mut(|field| {
                    field.input.set_accessibility_selection(
                        selection.anchor.character_index,
                        selection.focus.character_index,
                    );
                });
                Update::redraw()
            }
            _ => Update::none(),
        }
    }

    fn has_focus(&self) -> bool {
        self.controller.focused_field().is_some()
            || self
                .secret_visibility
                .as_ref()
                .is_some_and(|toggle| toggle.button.has_focus())
    }

    fn clear_focus(&mut self) -> bool {
        // Containers clear their children's focus before dispatching a pointer
        // press. Preserve the selection when that press targets the inline eye;
        // waiting until MouseInput would already have discarded it.
        self.preserve_selection_on_next_blur |= self
            .secret_visibility
            .as_ref()
            .is_some_and(|toggle| toggle.rect.contains(self.cursor_position));
        self.clear_focus_state()
    }

    fn focus_first(&mut self) -> bool {
        if let Some(toggle) = self.secret_visibility.as_mut() {
            toggle.button.clear_focus();
        }

        let was_focused = self.controller.focused_field().is_some();

        if !was_focused {
            self.model.with_field_mut(|field| {
                self.controller
                    .focus_field_and_select_all(slice::from_mut(field), Some(0))
            });
        }
        !was_focused
    }

    fn focus_last(&mut self) -> bool {
        if self.secret_visibility.is_some() {
            return self.focus_visibility_button();
        }

        let was_focused = self.controller.focused_field().is_some();

        if !was_focused {
            self.model.with_field_mut(|field| {
                self.controller
                    .focus_field_and_select_all(slice::from_mut(field), Some(0))
            });
        }
        !was_focused
    }

    fn advance_focus_within(&mut self, backwards: bool) -> bool {
        if backwards
            && self
                .secret_visibility
                .as_ref()
                .is_some_and(|toggle| toggle.button.has_focus())
        {
            if let Some(toggle) = self.secret_visibility.as_mut() {
                toggle.button.clear_focus();
            }

            self.model.with_field_mut(|field| {
                self.controller
                    .set_focused_field(slice::from_mut(field), Some(0));
            });
            return true;
        }

        if !backwards
            && self.controller.focused_field().is_some()
            && self.secret_visibility.is_some()
        {
            return self.focus_visibility_button();
        }

        self.clear_focus_state();
        false
    }

    fn measure(&mut self, fonts: &FontContext, available_width: f32) -> GuiResult<Measure> {
        let field = self.model.0.borrow();
        let style = field.data.style(&field.input);
        Ok(Measure {
            width: available_width,
            height: measure_text_input_height(
                fonts,
                &field.input,
                &style,
                field.data.label(),
                field.data.placeholder(),
                available_width,
            ),
        })
    }

    fn layout(&mut self, fonts: &FontContext, rect: Rect) -> GuiResult<()> {
        self.rect = rect;
        let has_visibility_button = self.model.with_field_mut(|field| {
            field.input.is_secret()
                && !field.input.is_multiline()
                && field
                    .data
                    .secret_visibility_label(field.input.is_secret_visible())
                    .is_some()
        });

        if has_visibility_button && self.secret_visibility.is_none() {
            self.secret_visibility = Some(Box::new(SecretVisibilityToggle::new()?));
        } else if !has_visibility_button {
            self.secret_visibility = None;
        }

        if let Some(toggle) = self.secret_visibility.as_mut() {
            // Accessibility and tab navigation must see the button before the
            // first paint. Drawing refines its bounds to the actual text row
            // when the field also contains an internal label.
            toggle.rect = Rect::new(
                (rect.right - BUTTON_WIDTH).max(rect.left),
                rect.top,
                rect.right,
                rect.bottom,
            );
            toggle.button.layout(fonts, toggle.rect)?;
        }

        Ok(())
    }

    fn draw(&mut self, canvas: &Canvas, fonts: &FontContext, caret_visible: bool) -> GuiResult<()> {
        let inline_preview = self.inline_suggestion_preview();
        let has_visibility_button = self.secret_visibility.is_some();
        let layout = self.model.with_field_mut(|field| {
            let style = field.data.style(&field.input);
            let spin_buttons = field.data.spin_buttons(&field.input);
            let suggestion_button = !field.input.is_secret()
                && field
                    .data
                    .suggestions(&field.input)
                    .is_some_and(|suggestions| !suggestions.is_empty());
            draw_text_input(
                canvas,
                fonts,
                &mut field.input,
                &style,
                TextInputProps {
                    label: field.data.label(),
                    placeholder: field.data.placeholder(),
                    inline_preview: inline_preview.as_deref(),
                    trailing_text: "",
                    spin_buttons,
                    suggestion_button,
                    trailing_button_width: if has_visibility_button {
                        BUTTON_WIDTH
                    } else {
                        0.0
                    },
                    outer_rect: self.rect,
                    focused: self.controller.focused_field().is_some(),
                    caret_visible,
                },
            )
        });

        if let Some(toggle) = self.secret_visibility.as_mut() {
            let field = self.model.0.borrow();
            let style = field.data.style(&field.input);
            // The renderer exposes the shaped text bounds so labels and font
            // metrics can change without independently guessing the icon's Y.
            let bounds = layout.text_bounds();
            let inset = style.focused_border_width.max(style.border_width);
            let rect = Rect::new(
                (self.rect.right - BUTTON_WIDTH).max(self.rect.left),
                (bounds.top - style.padding_y + inset).max(self.rect.top),
                self.rect.right - inset,
                self.rect.bottom - inset,
            );
            toggle.draw(
                canvas,
                fonts,
                rect,
                &style,
                field.input.is_secret_visible(),
                self.cursor_position,
            )?;
        }

        self.layouts.clear();
        self.layouts.push(layout);
        Ok(())
    }

    fn ime_allowed(&self) -> bool {
        self.controller.ime_allowed()
    }

    fn ime_cursor_area(&self) -> Option<ImeCursorArea> {
        let field = self.model.0.borrow();
        self.controller
            .ime_cursor_area(slice::from_ref(&*field), &self.layouts)
    }

    fn focused_rect(&self) -> Option<Rect> {
        self.secret_visibility
            .as_ref()
            .and_then(|toggle| toggle.button.focused_rect())
            .or_else(|| self.controller.focused_field().map(|_| self.rect))
    }

    fn should_dispatch_tab_to_focused_child(&self, backwards: bool) -> bool {
        !backwards
            && self.controller.focused_field().is_some()
            && self.inline_suggestion_preview().is_some()
    }

    fn cursor_icon(&self) -> CursorIcon {
        if self
            .secret_visibility
            .as_ref()
            .is_some_and(|toggle| toggle.rect.contains(self.cursor_position))
        {
            return CursorIcon::Pointer;
        }

        if self
            .layouts
            .iter()
            .any(|layout| layout.spin_hit_test(self.cursor_position).is_some())
        {
            return CursorIcon::Pointer;
        }

        if self
            .layouts
            .iter()
            .any(|layout| layout.suggestion_button_hit_test(self.cursor_position))
        {
            return CursorIcon::Pointer;
        }

        if self
            .layouts
            .iter()
            .any(|layout| layout.contains(self.cursor_position))
        {
            CursorIcon::Text
        } else {
            CursorIcon::Default
        }
    }
}
