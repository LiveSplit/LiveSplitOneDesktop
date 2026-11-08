//! Complete Widget interface implementation for the parent text-input state.
//!
//! Owns event routing, accessibility, focus traversal and layout/draw/IME/cursor
//! callbacks; parent helpers retain focus transitions and children implement the
//! existing suggestion/context-menu operations. Editing primitives belong to the
//! text-input subsystem and native-window lifetime belongs to the runner. Callers
//! supply localized chrome and keep callbacks on the UI thread. All short-circuits,
//! model borrows and redraw decisions stay within their input or paint responsibility.

use crate::{
    AccessibilityBuilder, EditingContext, FontContext, FrameRequest, GuiResult, ImeCursorArea,
    accessibility::{is_accessible_rect, rect_to_accesskit},
    platform::text_editor,
    text_input::{SelectionAppearance, TextInputProps, draw_text_input, measure_text_input_height},
    widgets::{
        Event, Measure, Update, Widget,
        text_input::{
            SecretVisibilityToggle, TextInput, TextInputChrome, secret_visibility::BUTTON_WIDTH,
        },
    },
};
use accesskit::{Action, ActionData, ActionRequest, Node, NodeId, Role};
use skia_safe::{Canvas, Contains, Rect};
use std::slice;
use winit::cursor::CursorIcon;

impl<T, Message> Widget<Message> for TextInput<T>
where
    T: TextInputChrome,
{
    fn handle_event(&mut self, event: Event<'_>) -> Update<Message> {
        let opened = self.open_pending_suggestions(&event);
        let mut update = self.handle_input_event(event.clone());
        update.needs_redraw |= self.handle_inline_help(event) || opened;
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

        let field = self.model.0.field.borrow();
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

        self.append_inline_actions(builder, path, nodes);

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
        if let Some(update) = self.apply_inline_action(path, request) {
            return update;
        }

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
        let field = self.model.0.field.borrow();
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

    fn frame_request(&self) -> FrameRequest {
        self.inline_actions
            .as_ref()
            .map_or(FrameRequest::default(), |actions| actions.frame_request())
            .merge(FrameRequest::deadline(self.pending_suggestions))
    }

    fn layout(&mut self, fonts: &FontContext, rect: Rect) -> GuiResult<()> {
        let bounds_changed = self.rect != rect;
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
            // when the field also contains an internal label. Retain those final
            // bounds on unchanged layouts: substituting provisional bounds on
            // every frame makes passive pointer refresh close a visible tooltip
            // before its popup can paint, then drawing restores the same target.
            if bounds_changed || toggle.rect.is_empty() {
                toggle.rect = Rect::new(
                    (rect.right - BUTTON_WIDTH).max(rect.left),
                    rect.top,
                    rect.right,
                    rect.bottom,
                );
            }

            toggle.button.layout(fonts, toggle.rect)?;
        }

        Ok(())
    }

    fn set_viewport(&mut self, viewport: Rect) {
        self.native.set_viewport(viewport);
    }

    fn draw(&mut self, canvas: &Canvas, fonts: &FontContext, caret_visible: bool) -> GuiResult<()> {
        // A native editor shows its own composition, so neither a completion
        // preview nor the placeholder may sit beside or under the text it is
        // composing; the committed model may still be empty meanwhile.
        let composing = self.native.composing();
        let inline_preview = if composing {
            None
        } else {
            self.inline_suggestion_preview()
        };
        let has_visibility_button = self.secret_visibility.is_some();
        let (layout, publication) = self.model.with_field_mut(|field| {
            let style = field.data.style(&field.input);
            let spin_buttons = field.data.spin_buttons(&field.input);
            let suggestion_button = !field.input.is_secret()
                && field
                    .data
                    .suggestions(&field.input)
                    .is_some_and(|suggestions| !suggestions.is_empty());
            let props = TextInputProps {
                label: field.data.label(),
                placeholder: if composing {
                    ""
                } else {
                    field.data.placeholder()
                },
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
                selection: SelectionAppearance::new(
                    self.controller.focused_field().is_some(),
                    self.selection_active,
                ),
                focused: self.window_active && self.controller.focused_field().is_some(),
                caret_visible,
            };
            let layout = draw_text_input(canvas, fonts, &mut field.input, &style, props);
            // Only a platform with a native text editor publishes the body.
            let publication = text_editor::SUPPORTED.then(|| {
                (
                    style.clone(),
                    props.inline_preview.is_some(),
                    props.suggestion_button,
                )
            });
            (layout, publication)
        });

        if let Some((style, inline, choices)) = publication {
            self.publish_native_area(&layout, &style, inline, choices);
        }

        if let Some(toggle) = self.secret_visibility.as_mut() {
            let field = self.model.0.field.borrow();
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
        self.layout_inline_help(fonts);
        Ok(())
    }

    fn ime_allowed(&self) -> bool {
        self.controller.ime_allowed()
    }

    fn editing(&self) -> Option<EditingContext> {
        // The eye is a separate keyboard control. A retained field selection
        // must not advertise text actions while that button owns focus.
        if self
            .secret_visibility
            .as_ref()
            .is_some_and(|toggle| toggle.button.has_focus())
        {
            return None;
        }

        let field = self.model.0.field.borrow();
        let mut context = self.controller.editing(slice::from_ref(&*field))?;
        // The native editor takes over from the press that focuses the field:
        // the candidate lets the runner attach it while that press is still
        // being delivered, so the native view interprets the press itself.
        context.native = self
            .native
            .candidate(&field.input, self.suggestion_popup_visible);
        Some(context)
    }

    fn ime_cursor_area(&self) -> Option<ImeCursorArea> {
        let field = self.model.0.field.borrow();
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
