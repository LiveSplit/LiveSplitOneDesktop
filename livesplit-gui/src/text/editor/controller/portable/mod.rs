//! This crate's own editing engine, for platforms without a native text editor.
//!
//! Interprets pointer presses and drags into carets and selections (with click
//! counting), keyboard input, IME events and translated edit commands, and
//! backs the custom context menu. The caller owns the clipboard session; the
//! controller enforces secret-field export and focused-field action semantics.
//! Logical focus and traversal belong to the parent module. Platforms with a
//! native text editor do not compile this engine.

mod commands;
mod drop_target;
// Windows and Linux key bindings; macOS bindings have their own tests.
#[cfg(all(test, not(target_os = "macos")))]
mod keyboard_tests;
#[cfg(test)]
mod tests;

use crate::{
    ClickSettings, TextClipboard, TextDragSource, diagnostics,
    graphics::{Point, Rect, text::Affinity},
    interaction::{
        bindings,
        events::{ElementState, Ime, ImeSurrounding, Key, KeyEvent, MouseButton, NamedKey},
        text_drag::Pending,
    },
    text::{
        editing::bindings as edit_bindings,
        editor::{
            EditCommand, FieldPointer, KillBuffer, TextInput, TextInputContextMenuAction,
            TextInputContextMenuState, TextInputController, TextInputField, TextInputLayout,
            editing, normalize_paste_text,
        },
        selection::{Click, ClickCount, Gesture, Hit},
    },
};
use std::{rc::Rc, time::Instant};

/// The engine's state between events.
pub(crate) struct Engine {
    clipboard: Option<TextClipboard>,
    drag_state: Option<DragState>,
    last_click: Option<Click>,
    // Allocated lazily for standalone controllers; application callers inject a
    // shared handle so kills can be yanked into another field or window.
    kill_buffer: Option<KillBuffer>,
}

impl Engine {
    pub(crate) fn new(clipboard: TextClipboard) -> Self {
        Self {
            // Building a form may construct many editors. A clipboard service
            // is only needed to transfer selected text or validate Paste when
            // opening the context menu. Keep ordinary capability queries local.
            clipboard: Some(clipboard),
            ..Self::hermetic()
        }
    }

    /// No clipboard service: the clipboard actions are then unavailable.
    pub(crate) fn hermetic() -> Self {
        Self {
            clipboard: None,
            drag_state: None,
            last_click: None,
            kill_buffer: None,
        }
    }

    /// The excerpt of the focused field that the input method may read
    /// (see `TextInput::ime_surrounding`).
    pub(crate) fn ime_surrounding(&self, input: &TextInput) -> Option<Rc<ImeSurrounding>> {
        Some(input.ime_surrounding())
    }

    pub(crate) fn availability(&self, input: &TextInput) -> editing::Availability {
        let mut availability = field_editing_actions(input);
        let clipboard = self.clipboard.is_some();
        availability.can_copy &= clipboard;
        availability.can_cut &= clipboard;
        availability.can_paste = clipboard;
        availability
    }

    /// Focus left `field`: an unfinished composition does not survive it.
    pub(crate) fn release<T>(&mut self, field: &mut TextInputField<T>) {
        field.input.clear_preedit();
    }

    /// Focus moved among `fields` fields. A drag ends; the last click stays
    /// (while its field exists), so the press that focused a field still
    /// counts toward a double click on it.
    pub(crate) fn focus_moved(&mut self, fields: usize) {
        self.last_click = self
            .last_click
            .filter(|last_click| last_click.target < fields);
        self.drag_state = None;
    }

    pub(crate) fn cancel_pointer(&mut self) {
        self.drag_state = None;
        self.last_click = None;
    }

    pub(crate) fn captures_pointer(&self) -> bool {
        self.drag_state.is_some()
    }
}

// Share the secret/selection/history policy with the custom context menu.
// That menu still probes pasteable text only when opened; native Edit menus
// validate the pasteboard format in their backend, never on timer frames.
fn field_editing_actions(input: &TextInput) -> editing::Availability {
    let can_copy = input.has_selection() && !input.is_secret_masked();
    editing::Availability {
        can_undo: input.can_undo(),
        can_redo: input.can_redo(),
        can_cut: can_copy,
        can_copy,
        can_paste: false,
        can_delete: input.has_selection(),
        can_select_all: !input.text().is_empty(),
    }
}

impl TextInputController {
    /// Share the caller's application-local kill buffer. Configure before input
    /// begins; replacing a handle deliberately leaves the old session's contents
    /// with its other owners. No clipboard service or native resource is touched.
    pub fn set_kill_buffer(&mut self, buffer: KillBuffer) {
        self.engine.kill_buffer = Some(buffer);
    }

    /// Execute a selector from the system's native text interpretation. Unsupported
    /// hosts/selectors return false. Feed a press through either this method or
    /// raw keyboard editing, never both; the native bridge owns that arbitration.
    /// False means no redraw, not permission to replay the original key.
    pub fn handle_standard_key_binding<T>(
        &mut self,
        fields: &mut [TextInputField<T>],
        layouts: &[TextInputLayout],
        selector: &str,
    ) -> bool {
        edit_bindings::standard_edit_command(selector)
            .is_some_and(|command| self.apply_edit_command(fields, layouts, command))
    }

    pub(crate) fn context_menu_requested(&self, event: &KeyEvent) -> bool {
        bindings::context_menu_requested(event, self.modifiers)
    }

    pub(crate) fn pointer_event<T>(
        &mut self,
        fields: &mut [TextInputField<T>],
        layouts: &[TextInputLayout],
        event: FieldPointer,
        source: Option<&dyn TextDragSource>,
        viewport: Option<Rect>,
    ) -> bool {
        let FieldPointer::Button {
            state,
            button,
            clicks: click_settings,
            ..
        } = event
        else {
            if let Some(source) = source
                && let Some((origin, image)) =
                    self.prepare_text_drag(self.cursor_position, fields, layouts, viewport, || {
                        source.image_scale()
                    })
            {
                source.start_editable(origin, image);
                return false;
            }
            return self.update_mouse_selection(fields, layouts, self.cursor_position);
        };

        if button != MouseButton::Left {
            return false;
        }

        match state {
            ElementState::Pressed => {
                self.begin_mouse_selection(
                    fields,
                    layouts,
                    self.cursor_position,
                    click_settings,
                    Instant::now(),
                    source,
                );

                true
            }
            ElementState::Released => {
                if let Some(DragState::Export {
                    field_index,
                    caret,
                    affinity,
                    ..
                }) = self.engine.drag_state.take()
                    && let Some(field) = fields.get_mut(field_index)
                {
                    field.input.set_caret(caret, false);
                    field.input.set_caret_affinity(affinity);
                    return true;
                }
                false
            }
        }
    }

    pub fn prepare_context_menu<T>(
        &mut self,
        fields: &mut [TextInputField<T>],
        layouts: &[TextInputLayout],
        point: Point,
    ) -> Option<TextInputContextMenuState> {
        let hit = self.hit_test_any_field(fields, layouts, point)?;
        self.focus_field(fields, Some(hit.field_index));

        let selection = fields[hit.field_index].input.selection_range();
        let clicked_in_selection = !selection.is_empty()
            && hit.hit.caret >= selection.start
            && hit.hit.caret <= selection.end;

        if !clicked_in_selection {
            let input = &mut fields[hit.field_index].input;
            input.set_caret(hit.hit.caret, false);
            input.set_caret_affinity(hit.hit.affinity);
        }

        self.focused_context_menu_state(fields)
    }

    /// Describe editing actions for the focused field without hit testing or
    /// moving its caret. Keyboard opening must preserve a Unicode selection even
    /// when the pointer is over another field or outside the window.
    pub fn focused_context_menu_state<T>(
        &mut self,
        fields: &[TextInputField<T>],
    ) -> Option<TextInputContextMenuState> {
        let field = fields.get(self.focused_field?)?;
        let actions = field_editing_actions(&field.input);
        let can_paste = self.clipboard_has_pasteable_text(field.input.is_multiline());

        Some(TextInputContextMenuState {
            can_cut: actions.can_cut,
            can_copy: actions.can_copy,
            can_paste,
            can_delete: actions.can_delete,
            can_select_all: actions.can_select_all,
        })
    }

    /// Keyboard and accessibility invoke the editing menu at the caret. Before
    /// the field's first paint there is no shaped text yet, so use its leading
    /// lower corner. The pointer path supplies its own event position.
    pub(crate) fn keyboard_context_menu<T>(
        &mut self,
        fields: &[TextInputField<T>],
        layouts: &[TextInputLayout],
        bounds: Rect,
    ) -> Option<(TextInputContextMenuState, Point)> {
        let index = self.focused_field?;
        let field = fields.get(index)?;
        let position = layouts
            .get(index)
            .and_then(|layout| layout.context_menu_position(&field.input, bounds))
            .unwrap_or(Point::new(bounds.left, bounds.bottom));
        Some((self.focused_context_menu_state(fields)?, position))
    }

    pub fn apply_context_menu_action<T>(
        &mut self,
        fields: &mut [TextInputField<T>],
        action: TextInputContextMenuAction,
    ) -> bool {
        let Some(index) = self.focused_field else {
            return false;
        };

        // The menu cannot select an empty value. Keyboard Select All keeps its
        // existing unconditional selection/preedit reset and redraw behavior.
        if matches!(action, TextInputContextMenuAction::SelectAll)
            && fields[index].input.text().is_empty()
        {
            return false;
        }

        let command = match action {
            TextInputContextMenuAction::Cut => EditCommand::Cut,
            TextInputContextMenuAction::Copy => EditCommand::Copy,
            TextInputContextMenuAction::Paste => EditCommand::Paste,
            TextInputContextMenuAction::Delete => EditCommand::DeleteSelection,
            TextInputContextMenuAction::SelectAll => EditCommand::SelectAll,
        };

        self.apply_edit_command(fields, &[], command)
    }

    pub fn handle_keyboard_input<T>(
        &mut self,
        fields: &mut [TextInputField<T>],
        layouts: &[TextInputLayout],
        event: &KeyEvent,
    ) -> bool {
        if event.state != ElementState::Pressed {
            return false;
        }

        if let Some(command) =
            edit_bindings::edit_shortcut(event.logical_key.as_ref(), self.modifiers)
        {
            // Recognition and redraw are independent. Copy or a failed paste
            // still owns this key and must not fall through to its event text.
            return self.apply_edit_command(fields, layouts, command);
        }

        if let Key::Named(named) = event.logical_key.as_ref() {
            let handled = self.handle_named_key(fields, layouts, named);

            // Backspace and Delete never type. A chord without a binding does
            // nothing, even if the layout attaches printable text to it.
            if handled || matches!(named, NamedKey::Backspace | NamedKey::Delete) {
                return handled;
            }
        }

        if edit_bindings::text_input_allowed(self.modifiers)
            && let Some(text) = event.text.as_ref()
        {
            return self.handle_text_input(fields, text.as_str());
        }

        false
    }

    pub fn handle_ime_event<T>(&mut self, fields: &mut [TextInputField<T>], event: Ime) -> bool {
        let Some(index) = self.focused_field else {
            return false;
        };

        let field = &mut fields[index].input;

        match event {
            Ime::Enabled => true,
            Ime::Preedit(text, cursor) => {
                field.set_preedit(text, cursor);
                true
            }
            Ime::Commit(text) => {
                field.commit_preedit(&text);
                true
            }
            Ime::Disabled => {
                field.clear_preedit();
                true
            }
            // Only Wayland sends these, relative to the excerpt the input
            // method knew. A request that cannot apply exactly is dropped
            // whole: deleting an approximation would corrupt text.
            Ime::DeleteSurrounding {
                before_bytes,
                after_bytes,
                surrounding,
            } => match surrounding
                .ok_or("the input method's view of the text is unknown")
                .and_then(|seen| field.delete_surrounding(before_bytes, after_bytes, &seen))
            {
                Ok(changed) => changed,
                Err(reason) => {
                    diagnostics::report(format_args!(
                        "[ime] Ignoring a surrounding-text deletion of {before_bytes} bytes \
                         before and {after_bytes} after: {reason}"
                    ));
                    false
                }
            },
        }
    }

    fn clipboard_set_text(&mut self, text: String) -> bool {
        self.engine
            .clipboard
            .as_ref()
            .is_some_and(|clipboard| clipboard.set_text(text))
    }

    fn clipboard_get_text(&mut self) -> Option<String> {
        self.engine.clipboard.as_ref()?.get_text()
    }

    fn clipboard_has_pasteable_text(&mut self, multiline: bool) -> bool {
        self.clipboard_get_text()
            .map(|text| !normalize_paste_text(&text, multiline).is_empty())
            .unwrap_or(false)
    }

    fn copy_selection<T>(&mut self, fields: &mut [TextInputField<T>], index: usize) -> bool {
        Self::transfer_selection(&mut fields[index].input, false, |text| {
            self.clipboard_set_text(text)
        })
    }

    fn cut_selection<T>(&mut self, fields: &mut [TextInputField<T>], index: usize) -> bool {
        Self::transfer_selection(&mut fields[index].input, true, |text| {
            self.clipboard_set_text(text)
        })
    }

    fn transfer_selection(
        input: &mut TextInput,
        cut: bool,
        write_clipboard: impl FnOnce(String) -> bool,
    ) -> bool {
        // Guard the shared keyboard/menu execution path, not just menu state:
        // a queued command may run after the user has masked the field again.
        if input.is_secret_masked() {
            return false;
        }

        let Some(text) = input.selected_text() else {
            return false;
        };

        if !write_clipboard(text) {
            return false;
        }

        // A failed or blocked cut must never silently delete the selection.
        if cut {
            input.replace_selection("");
        }

        true
    }

    fn paste_selection<T>(&mut self, fields: &mut [TextInputField<T>], index: usize) -> bool {
        let Some(text) = self.clipboard_get_text() else {
            return false;
        };

        let normalized = normalize_paste_text(&text, fields[index].input.is_multiline());

        if normalized.is_empty() {
            return false;
        }

        fields[index].input.replace_selection(&normalized);
        true
    }

    fn delete_selection<T>(&mut self, fields: &mut [TextInputField<T>], index: usize) -> bool {
        if !fields[index].input.has_selection() {
            return false;
        }

        fields[index].input.replace_selection("");
        true
    }

    fn hit_test_any_field<T>(
        &self,
        fields: &[TextInputField<T>],
        layouts: &[TextInputLayout],
        point: Point,
    ) -> Option<HitTest> {
        let field_index = layouts.iter().position(|layout| layout.contains(point))?;
        let hit = layouts[field_index].selection_hit(&fields[field_index].input, point, false);
        Some(HitTest { field_index, hit })
    }

    fn begin_mouse_selection<T>(
        &mut self,
        fields: &mut [TextInputField<T>],
        layouts: &[TextInputLayout],
        point: Point,
        click_settings: ClickSettings,
        now: Instant,
        source: Option<&dyn TextDragSource>,
    ) {
        let Some(hit) = self.hit_test_any_field(fields, layouts, point) else {
            self.focus_field(fields, None);
            self.engine.last_click = None;
            return;
        };

        let extend_existing =
            self.modifiers.shift_key() && self.focused_field == Some(hit.field_index);
        self.focus_field(fields, Some(hit.field_index));
        let count = Click::record(
            &mut self.engine.last_click,
            hit.field_index,
            point,
            now,
            click_settings,
            ClickCount::Triple,
        );
        let input = &mut fields[hit.field_index].input;
        if !self.modifiers.shift_key()
            && count == ClickCount::Single
            && let Some(source) = source
            && layouts[hit.field_index]
                .selected_text(input)
                .is_some_and(|s| s.contains(point))
        {
            self.engine.drag_state = Some(DragState::Export {
                field_index: hit.field_index,
                pending: Pending::new(point, source),
                caret: hit.hit.caret,
                affinity: hit.hit.affinity,
            });
            return;
        }
        let (gesture, selection) = count.begin(
            hit.hit,
            extend_existing.then(|| input.anchor()),
            &mut *input,
        );

        // A Shift-click keeps an active input-method composition. Applying a
        // new range through set_selection would end it, even at the same caret.
        if count == ClickCount::Single {
            input.set_caret(selection.focus, extend_existing);
        } else {
            input.set_selection(selection.anchor, selection.focus);
        }
        input.set_caret_affinity(selection.affinity);
        self.engine.drag_state = Some(DragState::Select {
            field_index: hit.field_index,
            gesture,
        });
    }

    fn update_mouse_selection<T>(
        &mut self,
        fields: &mut [TextInputField<T>],
        layouts: &[TextInputLayout],
        point: Point,
    ) -> bool {
        let Some(DragState::Select {
            field_index,
            gesture,
        }) = self.engine.drag_state
        else {
            return false;
        };

        let Some(layout) = layouts.get(field_index) else {
            return false;
        };

        let input = &mut fields[field_index].input;
        let hit = layout.selection_hit(input, point, gesture.extends_words());
        let selection = gesture.extend(input.anchor(), hit, &mut *input);
        input.set_selection(selection.anchor, selection.focus);
        input.set_caret_affinity(selection.affinity);

        true
    }

    fn move_vertical<T>(
        &mut self,
        fields: &mut [TextInputField<T>],
        layouts: &[TextInputLayout],
        field_index: usize,
        direction: i32,
        extend: bool,
    ) -> bool {
        let Some(layout) = layouts.get(field_index) else {
            return false;
        };

        layout.move_vertical(&mut fields[field_index].input, direction, extend)
    }

    fn move_to_line_boundary<T>(
        &mut self,
        fields: &mut [TextInputField<T>],
        layouts: &[TextInputLayout],
        field_index: usize,
        to_start: bool,
        extend: bool,
    ) -> bool {
        let Some(layout) = layouts.get(field_index) else {
            return false;
        };

        layout.move_to_line_boundary(&mut fields[field_index].input, to_start, extend)
    }

    fn handle_text_input<T>(&mut self, fields: &mut [TextInputField<T>], text: &str) -> bool {
        let Some(index) = self.focused_field else {
            return false;
        };

        if fields[index].input.has_active_preedit() {
            return false;
        }

        if text.chars().all(char::is_control) {
            return false;
        }

        fields[index].input.insert_text(text);
        true
    }

    fn handle_named_key<T>(
        &mut self,
        fields: &mut [TextInputField<T>],
        layouts: &[TextInputLayout],
        key: NamedKey,
    ) -> bool {
        edit_bindings::named_edit_command(key, self.modifiers)
            .is_some_and(|command| self.apply_edit_command(fields, layouts, command))
    }
}

#[derive(Clone, Copy)]
enum DragState {
    Select {
        field_index: usize,
        gesture: Gesture<usize>,
    },
    Export {
        field_index: usize,
        pending: Pending,
        caret: usize,
        affinity: Affinity,
    },
}

impl TextInputController {
    /// Consume a threshold crossing once. Both ordinary fields and compact
    /// popup fields export from the same retained geometry as their selection.
    /// Only a real export queries the window scale and rasterizes glyphs.
    fn prepare_text_drag<T>(
        &mut self,
        point: Point,
        fields: &mut [TextInputField<T>],
        layouts: &[TextInputLayout],
        viewport: Option<Rect>,
        scale: impl FnOnce() -> f64,
    ) -> Option<(Rc<crate::TextDragOrigin>, Option<crate::TextDragImage>)> {
        let (index, origin) = self.take_text_drag(point)?;
        let layout = layouts.get(index)?;
        let mut selected = layout.selected_text(&fields.get(index)?.input)?;
        let image = if viewport.is_some_and(|v| !selected.clip.intersect(v)) {
            None
        } else {
            crate::text::drag_preview::Preview::new(origin, scale()).and_then(|mut preview| {
                preview.draw(&selected);
                preview.finish()
            })
        };
        let origin = fields[index].input.begin_text_drag()?;
        Some((origin, image))
    }

    fn take_text_drag(&mut self, point: Point) -> Option<(usize, Point)> {
        let Some(DragState::Export {
            field_index,
            pending,
            ..
        }) = self.engine.drag_state
        else {
            return None;
        };
        if !pending.crossed(point) {
            return None;
        }
        self.engine.drag_state = None;
        self.engine.last_click = None;
        Some((field_index, pending.origin))
    }
}

#[derive(Clone, Copy)]
struct HitTest {
    field_index: usize,
    hit: Hit<usize>,
}
