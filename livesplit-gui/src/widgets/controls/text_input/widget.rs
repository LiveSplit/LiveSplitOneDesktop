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
    graphics::{Canvas, Point, Rect},
    interaction::events::CursorIcon,
    text::editor::{
        CaptionStatus, SelectionAppearance, TextInputCaption, TextInputField, TextInputProps,
        TextInputStatus, TextInputStatusMark,
        accessibility::{EditableField, FieldDocument},
        measure_text_input_height,
        native::Keys,
    },
    widgets::{
        Event, Measure, Update, Widget,
        controls::text_input::{
            SuggestionPopup, TextInput, TextInputChrome, TrailingButton,
            chrome::trailing_button::{BUTTON_WIDTH, TrailingButtonKind},
            suggestions::field_suggestion_popup,
        },
    },
};
use accesskit::{
    Action, ActionData, ActionRequest, AutoComplete, HasPopup, Live, Node, NodeId, Role,
};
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
        // The text body owns navigation even at a caret boundary or during
        // composition. Its separately focused trailing button can leave those
        // same keys to the pane.
        let field_key =
            matches!(event, Event::KeyboardInput(_)) && self.controller.focused_field().is_some();
        let mut update = self.handle_input_event(event.clone());
        update.key_handled |= field_key;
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
        let popup = field_suggestion_popup(&field);
        let mut node = Node::new(if field.input.is_secret_masked() {
            Role::PasswordInput
        } else if field.input.is_multiline() {
            Role::MultilineTextInput
        } else if popup.is_some() {
            Role::EditableComboBox
        } else {
            Role::TextInput
        });
        node.set_bounds(rect_to_accesskit(self.rect));

        if !field.data.accessibility_label().is_empty() {
            node.set_label(field.data.accessibility_label());
        }

        if let Some(hint) = field.data.caption().placeholder() {
            node.set_placeholder(hint);
        }

        // Hidden passwords are also masked for assistive technology. Revealing
        // explicitly switches to a normal text input, just like the web field.
        node.set_value(field.input.presentation_text(field.input.text()).as_ref());
        node.add_action(Action::Focus);
        node.add_action(Action::SetValue);
        node.add_action(Action::SetTextSelection);
        if let Some(popup) = popup {
            node.set_has_popup(match popup {
                SuggestionPopup::List { .. } => HasPopup::Listbox,
                SuggestionPopup::Menu => HasPopup::Menu,
            });
            node.set_auto_complete(AutoComplete::Both);
            node.set_expanded(self.suggestion_popup.expanded());
            if (popup.has_items() && !field.input.has_active_preedit())
                || self.suggestion_popup.expanded()
            {
                node.add_action(Action::Expand);
                node.add_action(Action::Collapse);
            }
        }
        let node_id = builder.push_text_input(
            path,
            node,
            EditableField {
                input: &field.input,
                document: &self.native.document,
                layout: self.pointer_layouts().first(),
                viewport: self.viewport,
            },
            field.data.validation_error(),
            nodes,
        );

        if self.controller.focused_field().is_some() {
            builder.set_focus(node_id);
        }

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
            (Action::Focus, _) => Update::redraw_if(self.focus_text_field()),
            (Action::Expand, _) => {
                if self.pending_suggestions.is_some() || !self.queue_suggestions() {
                    return Update::none();
                }
                self.focus_text_field();
                Update::redraw()
            }
            (Action::Collapse, _) => Update::redraw_if(self.close_suggestion_menu()),
            (Action::Blur, _) => {
                // Use the same commit or rollback hook as keyboard traversal.
                // Ignore stale requests after focus moved to an inline action.
                Update::redraw_if(
                    self.controller.focused_field().is_some() && self.clear_focus_state(),
                )
            }
            (Action::SetValue, Some(ActionData::Value(value))) => {
                self.focus_for_accessible_edit();
                self.model.with_field_mut(|field| {
                    field.input.select_all();
                    field.input.replace_selection(value.as_ref());
                });
                Update::redraw()
            }
            (Action::SetTextSelection, Some(ActionData::SetTextSelection(selection))) => {
                let Some((anchor, caret)) = self.native.document.selection(
                    &self.model.0.field.borrow().input,
                    request.target_node,
                    selection,
                ) else {
                    return Update::none();
                };
                self.focus_for_accessible_edit();
                self.model
                    .with_field_mut(|field| field.input.set_accessibility_selection(anchor, caret));
                Update::redraw()
            }
            _ => Update::none(),
        }
    }

    fn captures_pointer(&self) -> bool {
        self.controller.captures_pointer()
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
        let caption = field.data.caption();
        // Only a single-line field can report status. Its value is measured
        // at the single-line shaping width, so this reduction affects only
        // caption wrapping, exactly as it does when painted.
        let corner_width = shown_status(&field)
            .and_then(|_| CaptionStatus::for_caption(caption, &style, available_width))
            .map_or(0.0, |slot| slot.width);
        Ok(Measure {
            width: available_width,
            height: measure_text_input_height(
                fonts,
                &field.input,
                &style,
                caption,
                available_width - corner_width,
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
        self.suggestion_popup.layout(rect);
        let bounds_changed = self.rect != rect;
        self.rect = rect;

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

        let initial_button_rect = self
            .trailing_button
            .as_ref()
            .filter(|toggle| bounds_changed || toggle.rect.is_empty())
            .map(|toggle| match toggle.kind {
                TrailingButtonKind::Retry => self.status_rect(),
                TrailingButtonKind::Visibility(_) => Rect::new(
                    (rect.right - BUTTON_WIDTH).max(rect.left),
                    rect.top,
                    rect.right,
                    rect.bottom,
                ),
            });

        if let Some(toggle) = self.trailing_button.as_mut() {
            // Accessibility and tab navigation must see the button before the
            // first paint. Drawing refines any provisional bounds. Retain those final
            // bounds on unchanged layouts: substituting provisional bounds on
            // every frame makes passive pointer refresh close a visible tooltip
            // before its popup can paint, then drawing restores the same target.
            if let Some(rect) = initial_button_rect {
                toggle.rect = rect;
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
        let layout = self.model.with_field_mut(|field| {
            let style = field.data.style(&field.input);
            let spin_buttons = field.data.spin_buttons(&field.input);
            let suggestion_button =
                field_suggestion_popup(field).is_some_and(SuggestionPopup::has_items);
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
                caption: match field.data.caption() {
                    TextInputCaption::Placeholder(_) if composing => TextInputCaption::None,
                    caption => caption,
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
            // The accessibility document needs a paint stamp even on platforms
            // that draw the editor themselves. The body records it before
            // deciding whether this platform also needs a native editing area.
            self.native.draw(
                canvas,
                fonts,
                &mut field.input,
                &style,
                props,
                Keys {
                    inline: props.inline_preview.is_some(),
                    choices: props.suggestion_button,
                    list_open: self.suggestion_popup.requested(),
                    grid: field.data.vertical_navigation(),
                },
            )
        });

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
        self.painted_rect = self.rect;
        #[cfg(win32_backend)]
        {
            self.painted_revision = Some(self.model.0.field.borrow().input.revision());
        }
        self.layout_inline_help(fonts);
        Ok(())
    }

    fn ime_allowed(&self) -> bool {
        self.controller.ime_allowed()
    }

    fn contains_focused_text(&self, position: Point) -> bool {
        self.controller.focused_field().is_some()
            && self.viewport.is_none_or(|clip| clip.contains(position))
            && self.pointer_icon_at(position) == CursorIcon::Text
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
            .candidate(&field.input, self.suggestion_popup.requested());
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
        self.pointer_icon_at(self.cursor_position)
    }
}

/// The status `field` shows: its chrome's, on plain single-line fields only
/// (see `TextInputChrome::status`). Painting, accessibility, the retry button
/// and the spinner's animation all ask this, so none of them presents a
/// status the others do not.
///
/// Layout and painting ask on every frame, including for rows scrolled out
/// of view, so the cheap status (which must not allocate) is asked first;
/// spin buttons, which numeric chromes compute by parsing the text, only
/// when there is a status to place.
fn shown_status<T: TextInputChrome>(field: &TextInputField<T>) -> Option<TextInputStatus<'_>> {
    if field.input.is_multiline() || field.input.is_secret() {
        return None;
    }

    let status = field.data.status(&field.input)?;
    field
        .data
        .spin_buttons(&field.input)
        .is_none()
        .then_some(status)
}

impl<T: TextInputChrome> TextInput<T> {
    fn pointer_icon_at(&self, position: Point) -> CursorIcon {
        if self
            .trailing_button
            .as_ref()
            .is_some_and(|toggle| toggle.rect.contains(position))
        {
            return CursorIcon::Pointer;
        }

        let layouts = self.pointer_layouts();

        if layouts
            .iter()
            .any(|layout| layout.spin_hit_test(position).is_some())
        {
            return CursorIcon::Pointer;
        }

        if layouts
            .iter()
            .any(|layout| layout.suggestion_button_hit_test(position))
        {
            return CursorIcon::Pointer;
        }

        // A busy spinner is no text and no control.
        if layouts
            .iter()
            .any(|layout| layout.status_hit_test(position))
        {
            return CursorIcon::Default;
        }

        if layouts.iter().any(|layout| layout.contains(position)) {
            CursorIcon::Text
        } else {
            CursorIcon::Default
        }
    }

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
