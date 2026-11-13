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
    graphics::{Canvas, Rect},
    input::CursorIcon,
    platform::text_editor,
    text_input::{
        SelectionAppearance, TextInputField, TextInputProps, TextInputStatus, TextInputStatusMark,
        draw_text_input, measure_text_input_height,
    },
    widgets::{
        Event, Measure, Update, Widget,
        text_input::{
            TextInput, TextInputChrome, TrailingButton,
            trailing_button::{BUTTON_WIDTH, TrailingButtonKind},
        },
    },
};
use accesskit::{Action, ActionData, ActionRequest, Live, Node, NodeId, Role};
use std::{
    slice,
    time::{Duration, Instant},
};

/// One revolution of the busy spinner.
const SPINNER_PERIOD: Duration = Duration::from_millis(900);
/// The accessibility path of the status announcement, after the inline
/// actions' (see `actions`). Busy and failed work share it, so the change from
/// one to the other is one live region changing and gets announced.
const STATUS_PATH: usize = 4;

/// The trailing button a field needs, without the button's state.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Wanted {
    Visibility,
    Retry,
}

impl<T, Message> Widget<Message> for TextInput<T>
where
    T: TextInputChrome,
{
    fn handle_event(&mut self, event: Event<'_>) -> Update<Message> {
        if let Event::Frame { now, .. } = event {
            self.frame_time = Some(now);
        }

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

        let status = shown_status(&field);

        // Busy work is progress; failed work is a status message. The retry
        // button below also carries the failure, but only as its description,
        // which nothing announces when it appears.
        let announcement = match status {
            Some(TextInputStatus::Busy { description }) => {
                Some((Role::ProgressIndicator, description))
            }
            Some(TextInputStatus::Failed { description, .. }) => Some((Role::Status, description)),
            None => None,
        };

        if let Some((role, description)) = announcement
            && let rect = self.status_rect()
            && is_accessible_rect(rect)
        {
            let mut node = Node::new(role);
            node.set_label(description);
            // Announced when it appears or changes, without interrupting.
            node.set_live(Live::Polite);
            node.set_bounds(rect_to_accesskit(rect));
            path.push(STATUS_PATH);
            nodes.push(builder.push_node(path, node, Vec::new()));
            path.pop();
        }

        let trailing = self.trailing_button.as_ref().and_then(|toggle| {
            let (label, description) = match &toggle.kind {
                TrailingButtonKind::Visibility(_) => (
                    field
                        .data
                        .secret_visibility_label(field.input.is_secret_visible())?,
                    None,
                ),
                TrailingButtonKind::Retry => match status? {
                    TextInputStatus::Failed { description, retry } => (retry, Some(description)),
                    TextInputStatus::Busy { .. } => return None,
                },
            };
            Some((toggle, label, description))
        });

        if let Some((toggle, label, description)) = trailing
            && is_accessible_rect(toggle.rect)
        {
            let mut node = Node::new(Role::Button);
            node.set_label(label);

            if let Some(description) = description {
                node.set_description(description);
            }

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

        if path == [0] && self.trailing_button.is_some() {
            return match request.action {
                Action::Click => {
                    self.activate_trailing_button();
                    Update::redraw()
                }
                Action::Focus => Update::redraw_if(self.focus_trailing_button()),
                Action::Blur => Update::redraw_if(
                    self.trailing_button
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
                if let Some(toggle) = self.trailing_button.as_mut() {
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
                .trailing_button
                .as_ref()
                .is_some_and(|toggle| toggle.button.has_focus())
    }

    fn clear_focus(&mut self) -> bool {
        // Containers clear their children's focus before dispatching a pointer
        // press. Preserve the selection when that press targets the trailing
        // button; waiting until MouseInput would already have discarded it.
        self.preserve_selection_on_next_blur |= self
            .trailing_button
            .as_ref()
            .is_some_and(|toggle| toggle.rect.contains(self.cursor_position));
        self.clear_focus_state()
    }

    fn focus_first(&mut self) -> bool {
        if let Some(toggle) = self.trailing_button.as_mut() {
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
        if self.trailing_button.is_some() {
            return self.focus_trailing_button();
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
                .trailing_button
                .as_ref()
                .is_some_and(|toggle| toggle.button.has_focus())
        {
            if let Some(toggle) = self.trailing_button.as_mut() {
                toggle.button.clear_focus();
            }

            self.model.with_field_mut(|field| {
                self.controller
                    .set_focused_field(slice::from_mut(field), Some(0));
            });
            return true;
        }

        if !backwards && self.controller.focused_field().is_some() && self.trailing_button.is_some()
        {
            return self.focus_trailing_button();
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
            .merge(FrameRequest::new(self.spinner_animates(), None))
    }

    fn layout(&mut self, fonts: &FontContext, rect: Rect) -> GuiResult<()> {
        let bounds_changed = self.rect != rect;
        self.rect = rect;

        // The last paint's geometry (text, spin and suggestion buttons, the
        // status slot, the caret for the input method) is where the field
        // was. A field that moved is painted again before it shows, which
        // records the new geometry, but containers skip painting fields
        // scrolled out of view; keeping the old geometry would let pointer
        // input reach a hidden field at the place it was last painted.
        if bounds_changed {
            self.layouts.clear();
        }

        let wanted = self.model.with_field_mut(|field| {
            if field.input.is_multiline() {
                None
            } else if field.input.is_secret() {
                field
                    .data
                    .secret_visibility_label(field.input.is_secret_visible())
                    .map(|_| Wanted::Visibility)
            } else {
                matches!(shown_status(field), Some(TextInputStatus::Failed { .. }))
                    .then_some(Wanted::Retry)
            }
        });
        let current = self
            .trailing_button
            .as_ref()
            .map(|toggle| match toggle.kind {
                TrailingButtonKind::Visibility(_) => Wanted::Visibility,
                TrailingButtonKind::Retry => Wanted::Retry,
            });

        if wanted != current {
            // A retry button disappears once its work restarts, usually right
            // after it was activated. Focus returns to the text rather than
            // leaving the window without a focused control.
            let had_focus = self
                .trailing_button
                .as_ref()
                .is_some_and(|toggle| toggle.button.has_focus());
            self.trailing_button = match wanted {
                Some(Wanted::Visibility) => Some(Box::new(TrailingButton::visibility()?)),
                Some(Wanted::Retry) => Some(Box::new(TrailingButton::retry())),
                None => None,
            };

            if had_focus {
                self.model.with_field_mut(|field| {
                    self.controller
                        .set_focused_field(slice::from_mut(field), Some(0));
                });
            }
        }

        let status_rect = self.status_rect();

        if let Some(toggle) = self.trailing_button.as_mut() {
            // Accessibility and tab navigation must see the button before the
            // first paint. Drawing refines its bounds to the actual text row
            // when the field also contains an internal label. Retain those final
            // bounds on unchanged layouts: substituting provisional bounds on
            // every frame makes passive pointer refresh close a visible tooltip
            // before its popup can paint, then drawing restores the same target.
            if bounds_changed || toggle.rect.is_empty() {
                toggle.rect = match toggle.kind {
                    TrailingButtonKind::Retry => status_rect,
                    TrailingButtonKind::Visibility(_) => Rect::new(
                        (rect.right - BUTTON_WIDTH).max(rect.left),
                        rect.top,
                        rect.right,
                        rect.bottom,
                    ),
                };
            }

            toggle.button.layout(fonts, toggle.rect)?;
        }

        Ok(())
    }

    fn set_viewport(&mut self, viewport: Rect) {
        self.viewport = Some(viewport);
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
        // Only the eye takes width of its own; a retry button covers the
        // status slot.
        let has_visibility_button = self
            .trailing_button
            .as_ref()
            .is_some_and(|toggle| matches!(toggle.kind, TrailingButtonKind::Visibility(_)));
        let frame_time = self.frame_time;
        let spinner_started = &mut self.spinner_started;
        let (layout, publication) = self.model.with_field_mut(|field| {
            let style = field.data.style(&field.input);
            let spin_buttons = field.data.spin_buttons(&field.input);
            let suggestion_button = !field.input.is_secret()
                && field
                    .data
                    .suggestions(&field.input)
                    .is_some_and(|suggestions| !suggestions.is_empty());
            let status = match shown_status(field) {
                Some(TextInputStatus::Busy { .. }) => {
                    // Turn from when the spinner first showed, at the time of
                    // the frame being drawn, so every frame advances it evenly.
                    let now = frame_time.unwrap_or_else(Instant::now);
                    let started = *spinner_started.get_or_insert(now);
                    let turn = now.saturating_duration_since(started).as_secs_f32()
                        / SPINNER_PERIOD.as_secs_f32();
                    Some(TextInputStatusMark::Busy { turn })
                }
                Some(TextInputStatus::Failed { .. }) => {
                    *spinner_started = None;
                    Some(TextInputStatusMark::Failed)
                }
                None => {
                    *spinner_started = None;
                    None
                }
            };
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
                status,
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

        if let Some(toggle) = self.trailing_button.as_mut() {
            let field = self.model.0.field.borrow();
            let style = field.data.style(&field.input);
            // The renderer exposes the shaped text bounds so labels and font
            // metrics can change without independently guessing the icon's Y.
            let bounds = layout.text_bounds();
            let inset = style.focused_border_width.max(style.border_width);

            let rect = match toggle.kind {
                // The retry button is the warning sign the renderer drew.
                TrailingButtonKind::Retry if let Some(rect) = layout.status_rect() => rect,
                _ => Rect::new(
                    (self.rect.right - BUTTON_WIDTH).max(self.rect.left),
                    (bounds.top - style.padding_y + inset).max(self.rect.top),
                    self.rect.right - inset,
                    self.rect.bottom - inset,
                ),
            };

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
        // The trailing button is a separate keyboard control. A retained field
        // selection must not advertise text actions while that button owns
        // focus.
        if self
            .trailing_button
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
        self.trailing_button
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
            .trailing_button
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

        // A busy spinner is no text and no control.
        if self.layouts.iter().any(|layout| {
            layout
                .status_rect()
                .is_some_and(|rect| rect.contains(self.cursor_position))
        }) {
            return CursorIcon::Default;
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

/// The status `field` shows: its chrome's, on plain single-line fields only
/// (see `TextInputChrome::status`). Painting, accessibility, the retry button
/// and the spinner's animation all ask this, so none of them presents a
/// status the others do not.
fn shown_status<T: TextInputChrome>(field: &TextInputField<T>) -> Option<TextInputStatus<'_>> {
    if field.input.is_multiline()
        || field.input.is_secret()
        || field.data.spin_buttons(&field.input).is_some()
    {
        return None;
    }

    field.data.status(&field.input)
}

impl<T: TextInputChrome> TextInput<T> {
    /// Whether the busy spinner needs frames: it showed, its work still runs
    /// and its slot is in view. Painting clears the spinner when the work
    /// ends, but containers skip painting fields scrolled out of view, so the
    /// work and the slot's visibility are checked here as well; otherwise a
    /// hidden spinner, or one whose work ended while hidden, would keep an
    /// idle window drawing frames.
    fn spinner_animates(&self) -> bool {
        if self.spinner_started.is_none() {
            return false;
        }

        let busy = matches!(
            shown_status(&self.model.0.field.borrow()),
            Some(TextInputStatus::Busy { .. })
        );

        busy && self
            .viewport
            .is_none_or(|viewport| viewport.intersects(self.status_rect()))
    }
}
