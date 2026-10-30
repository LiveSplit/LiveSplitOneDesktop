//! Text-input event control, clipboard admission and editing action contracts.
//!
//! Callers supply fields and route events on the UI thread; rendering and menu
//! localization belong to separate inputs. Clipboard ownership stays local to the
//! controller, preserving secret-field export and focused-field action semantics.

mod commands;

use crate::{
    ClickSettings, ImeCursorArea, diagnostics, platform,
    text_input::{
        EditCommand, KillBuffer, TextInput, TextInputField, TextInputHit, TextInputLayout, editing,
        normalize_paste_text, text::line_boundary_range,
    },
};
use arboard::{Clipboard, Error as ClipboardError};
use skia_safe::Point;
use std::time::Instant;
use winit::{
    event::{ElementState, Ime, KeyEvent, MouseButton},
    keyboard::{Key, ModifiersState, NamedKey},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TextInputContextMenuAction {
    Cut,
    Copy,
    Paste,
    Delete,
    SelectAll,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct TextInputContextMenuState {
    pub can_cut: bool,
    pub can_copy: bool,
    pub can_paste: bool,
    pub can_delete: bool,
    pub can_select_all: bool,
}

/// Complete caller-supplied text for the five standard editing actions.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TextInputContextMenuLabels {
    pub cut: String,
    pub copy: String,
    pub paste: String,
    pub delete: String,
    pub select_all: String,
}

pub struct TextInputController {
    clipboard: Option<Clipboard>,
    modifiers: ModifiersState,
    cursor_position: Point,
    focused_field: Option<usize>,
    editing_focus: editing::Focus,
    drag_state: Option<DragState>,
    last_click: Option<ClickState>,
    // Allocated lazily for standalone controllers; application callers inject a
    // shared handle so kills can be yanked into another field or window.
    kill_buffer: Option<KillBuffer>,
}

impl Default for TextInputController {
    fn default() -> Self {
        Self::new()
    }
}

impl TextInputController {
    pub fn new() -> Self {
        Self {
            clipboard: Clipboard::new()
                .inspect_err(|error| {
                    diagnostics::report(format_args!(
                        "Cannot initialize text-input clipboard: {error}"
                    ))
                })
                .ok(),
            modifiers: ModifiersState::empty(),
            cursor_position: Point::new(0.0, 0.0),
            focused_field: Some(0),
            editing_focus: editing::Focus::default(),
            drag_state: None,
            last_click: None,
            kill_buffer: None,
        }
    }

    pub fn focused_field(&self) -> Option<usize> {
        self.focused_field
    }

    /// Describe the currently focused field without touching native clipboard
    /// contents. The caller must clear focus before replacing its field storage.
    /// Selection/history changes reuse the lease; moving focus invalidates it.
    pub fn editing<T>(&self, fields: &[TextInputField<T>]) -> Option<editing::Context> {
        let input = &fields.get(self.focused_field?)?.input;
        let mut availability = Self::field_editing_actions(input);
        let clipboard = self.clipboard.is_some();
        availability.can_copy &= clipboard;
        availability.can_cut &= clipboard;
        availability.can_paste = clipboard;
        Some(editing::Context {
            target: self.editing_focus.token(),
            availability,
        })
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

    /// Share the caller's application-local kill buffer. Configure before input
    /// begins; replacing a handle deliberately leaves the old session's contents
    /// with its other owners. No clipboard service or native resource is touched.
    pub fn set_kill_buffer(&mut self, buffer: KillBuffer) {
        self.kill_buffer = Some(buffer);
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
        platform::input::standard_edit_command(selector)
            .is_some_and(|command| self.apply_edit_command(fields, layouts, command))
    }

    pub(crate) fn context_menu_requested(&self, event: &KeyEvent) -> bool {
        platform::input::context_menu_requested(event, self.modifiers)
    }

    pub fn set_focused_field<T>(&mut self, fields: &mut [TextInputField<T>], index: Option<usize>) {
        self.focus_field(fields, index);
    }

    pub fn ime_allowed(&self) -> bool {
        self.focused_field.is_some()
    }

    pub fn ime_cursor_area<T>(
        &self,
        fields: &[TextInputField<T>],
        layouts: &[TextInputLayout],
    ) -> Option<ImeCursorArea> {
        let index = self.focused_field?;
        let mut area = layouts.get(index)?.ime_cursor_area()?;
        // Read current model state, not just the last rendered layout: focus or
        // secrecy can change before the next frame has rebuilt the caret area.
        area.hint = fields.get(index)?.input.ime_hint();
        Some(area)
    }

    pub fn handle_focus_changed<T>(
        &mut self,
        fields: &mut [TextInputField<T>],
        focused: bool,
    ) -> bool {
        if focused {
            return false;
        }

        self.blur(fields, true)
    }

    pub fn blur<T>(&mut self, fields: &mut [TextInputField<T>], clear_selection: bool) -> bool {
        let changed = self.focused_field.is_some();
        self.clear_all_preedit(fields);
        self.focus_field_with_selection(fields, None, clear_selection);
        changed
    }

    pub fn focus_field_and_select_all<T>(
        &mut self,
        fields: &mut [TextInputField<T>],
        index: Option<usize>,
    ) -> bool {
        let target = index.filter(|&index| index < fields.len());
        let changed_focus = self.focused_field != target;
        self.focus_field(fields, target);

        let changed_selection = target
            .map(|index| self.select_all(fields, index))
            .unwrap_or(false);

        changed_focus || changed_selection
    }

    pub fn handle_modifiers_changed(&mut self, modifiers: ModifiersState) {
        self.modifiers = modifiers;
    }

    /// End pointer ownership without invalidating the logical editing target.
    /// Native window deactivation can transfer input to a text-service panel;
    /// its eventual insertion still belongs to this field and selection.
    pub(crate) fn cancel_pointer_gesture(&mut self) {
        self.drag_state = None;
        self.last_click = None;
        self.modifiers = ModifiersState::empty();
    }

    /// Update hit testing without continuing an in-progress drag or selection.
    pub fn set_pointer_position(&mut self, position: Point) {
        self.cursor_position = position;
    }

    pub fn handle_cursor_moved<T>(
        &mut self,
        fields: &mut [TextInputField<T>],
        layouts: &[TextInputLayout],
        position: Point,
    ) -> bool {
        self.cursor_position = position;
        self.update_mouse_selection(fields, layouts, position)
    }

    /// Apply pointer input using the caller's current cached repeat limits.
    /// Limits and retained layouts must use the same logical coordinate space;
    /// timing and target history stay here, independently of native observation.
    pub fn handle_mouse_input<T>(
        &mut self,
        fields: &mut [TextInputField<T>],
        layouts: &[TextInputLayout],
        state: ElementState,
        button: MouseButton,
        click_settings: ClickSettings,
    ) -> bool {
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
                );

                true
            }
            ElementState::Released => {
                self.drag_state = None;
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
            && hit.hit.text_index >= selection.start
            && hit.hit.text_index <= selection.end;

        if !clicked_in_selection {
            fields[hit.field_index]
                .input
                .set_caret(hit.hit.text_index, false);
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
        let actions = Self::field_editing_actions(&field.input);
        let can_paste = self.clipboard_has_pasteable_text(field.input.is_multiline());

        Some(TextInputContextMenuState {
            can_cut: actions.can_cut,
            can_copy: actions.can_copy,
            can_paste,
            can_delete: actions.can_delete,
            can_select_all: actions.can_select_all,
        })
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

    /// Interpret a pressed key using the same backend policy as normal editing.
    /// Widgets can augment a recognized intent without guessing platform keys.
    pub(crate) fn edit_command_for_key(&self, event: &KeyEvent) -> Option<EditCommand> {
        platform::input::command_for_key(event, self.modifiers)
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
            platform::input::edit_shortcut(event.logical_key.as_ref(), self.modifiers)
        {
            // Recognition and redraw are independent. Copy or a failed paste
            // still owns this key and must not fall through to its event text.
            return self.apply_edit_command(fields, layouts, command);
        }

        if let Key::Named(named) = event.logical_key.as_ref()
            && self.handle_named_key(fields, layouts, named)
        {
            return true;
        }

        if platform::input::text_input_allowed(self.modifiers)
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
            // The newer winit backend can request surrounding text deletion during IME
            // composition. We do not have a first-class editing primitive for that yet, so we
            // ignore it rather than attempting an incomplete emulation that could corrupt text.
            Ime::DeleteSurrounding { .. } => false,
        }
    }

    fn clear_all_preedit<T>(&mut self, fields: &mut [TextInputField<T>]) {
        for field in fields {
            field.input.clear_preedit();
        }
    }

    fn focus_field<T>(&mut self, fields: &mut [TextInputField<T>], index: Option<usize>) {
        self.focus_field_with_selection(fields, index, true);
    }

    fn focus_field_with_selection<T>(
        &mut self,
        fields: &mut [TextInputField<T>],
        index: Option<usize>,
        clear_previous_selection: bool,
    ) {
        let index = index.filter(|&index| index < fields.len());

        if self.focused_field == index {
            return;
        }

        if let Some(previous) = self
            .focused_field
            .filter(|&previous| previous < fields.len())
        {
            fields[previous].input.clear_preedit();

            if clear_previous_selection {
                fields[previous].input.clear_selection();
            }
        }

        self.editing_focus.reset();
        self.focused_field = index;
        self.last_click = self
            .last_click
            .filter(|last_click| last_click.field_index < fields.len());
        self.drag_state = self
            .drag_state
            .filter(|drag_state| drag_state.field_index < fields.len());
        self.drag_state = None;
    }

    fn cycle_focus<T>(
        &mut self,
        fields: &mut [TextInputField<T>],
        backwards: bool,
        select_all: bool,
    ) {
        if fields.is_empty() {
            self.focus_field(fields, None);
            return;
        }

        let next = match self.focused_field {
            Some(current) if backwards => {
                if current == 0 {
                    fields.len() - 1
                } else {
                    current - 1
                }
            }
            Some(current) => (current + 1) % fields.len(),
            None => 0,
        };

        self.focus_field(fields, Some(next));

        if select_all {
            // The enclosing focus traversal already invalidates selection and caret state.
            let _ = self.select_all(fields, next);
        }
    }

    fn clipboard_set_text(&mut self, text: String) -> bool {
        let Some(clipboard) = &mut self.clipboard else {
            return false;
        };

        clipboard
            .set_text(text)
            .inspect_err(|error| {
                diagnostics::report(format_args!("Cannot copy text to clipboard: {error}"))
            })
            .is_ok()
    }

    fn clipboard_get_text(&mut self) -> Option<String> {
        match self.clipboard.as_mut()?.get_text() {
            Ok(text) => Some(text),
            // Availability probes are normal when another app has no text.
            Err(ClipboardError::ContentNotAvailable) => None,
            Err(error) => {
                diagnostics::report(format_args!("Cannot read text from clipboard: {error}"));
                None
            }
        }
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

    fn select_all<T>(&mut self, fields: &mut [TextInputField<T>], index: usize) -> bool {
        if fields[index].input.text().is_empty() {
            return false;
        }

        fields[index].input.select_all();
        true
    }

    fn hit_test_in_field<T>(
        &self,
        fields: &[TextInputField<T>],
        layouts: &[TextInputLayout],
        field_index: usize,
        point: Point,
    ) -> Option<HitTest> {
        let layout = layouts.get(field_index)?;
        let hit = layout.hit_test(&fields[field_index].input, point);

        Some(HitTest { field_index, hit })
    }

    fn hit_test_any_field<T>(
        &self,
        fields: &[TextInputField<T>],
        layouts: &[TextInputLayout],
        point: Point,
    ) -> Option<HitTest> {
        let field_index = layouts.iter().position(|layout| layout.contains(point))?;
        self.hit_test_in_field(fields, layouts, field_index, point)
    }

    fn select_word_at_hit<T>(
        &mut self,
        fields: &mut [TextInputField<T>],
        layouts: &[TextInputLayout],
        hit: &HitTest,
    ) {
        let Some(layout) = layouts.get(hit.field_index) else {
            return;
        };

        layout.select_word_at_hit(&mut fields[hit.field_index].input, hit.hit);
    }

    fn select_text_line_at_hit<T>(&mut self, fields: &mut [TextInputField<T>], hit: &HitTest) {
        let input = &mut fields[hit.field_index].input;

        // Newlines are masked too. Triple-click must not recover their real
        // positions from the original value, even in a multiline secret field.
        if input.is_secret_masked() {
            input.select_all();
            return;
        }

        let range = line_boundary_range(input.text(), hit.hit.text_index);
        input.set_selection(range.start, range.end);
    }

    fn begin_mouse_selection<T>(
        &mut self,
        fields: &mut [TextInputField<T>],
        layouts: &[TextInputLayout],
        point: Point,
        click_settings: ClickSettings,
        now: Instant,
    ) {
        let Some(hit) = self.hit_test_any_field(fields, layouts, point) else {
            self.focus_field(fields, None);
            self.last_click = None;
            return;
        };

        let extend_existing =
            self.modifiers.shift_key() && self.focused_field == Some(hit.field_index);
        let repeated_click = self.last_click.as_ref().is_some_and(|last_click| {
            last_click.field_index == hit.field_index
                && now
                    .checked_duration_since(last_click.instant)
                    .is_some_and(|elapsed| {
                        click_settings.is_repeat(elapsed, last_click.position, point)
                    })
        });
        let click_count = if repeated_click {
            self.last_click
                .map_or(1, |last_click| last_click.count.saturating_add(1))
        } else {
            1
        };

        self.focus_field(fields, Some(hit.field_index));

        if click_count >= 3 {
            self.select_text_line_at_hit(fields, &hit);
        } else if click_count == 2 {
            self.select_word_at_hit(fields, layouts, &hit);
        } else {
            fields[hit.field_index]
                .input
                .set_caret(hit.hit.text_index, extend_existing);
            self.drag_state = Some(DragState {
                field_index: hit.field_index,
                anchor: fields[hit.field_index].input.anchor(),
            });
        }

        self.last_click = Some(ClickState {
            count: click_count,
            field_index: hit.field_index,
            position: point,
            instant: now,
        });
    }

    fn update_mouse_selection<T>(
        &mut self,
        fields: &mut [TextInputField<T>],
        layouts: &[TextInputLayout],
        point: Point,
    ) -> bool {
        let Some(drag_state) = self.drag_state else {
            return false;
        };

        let Some(hit) = self.hit_test_in_field(fields, layouts, drag_state.field_index, point)
        else {
            return false;
        };

        fields[drag_state.field_index]
            .input
            .set_selection(drag_state.anchor, hit.hit.text_index);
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
        platform::input::named_edit_command(key, self.modifiers)
            .is_some_and(|command| self.apply_edit_command(fields, layouts, command))
    }
}

#[derive(Clone, Copy)]
struct DragState {
    field_index: usize,
    anchor: usize,
}

#[derive(Clone, Copy)]
struct ClickState {
    count: u8,
    field_index: usize,
    position: Point,
    instant: Instant,
}

#[derive(Clone, Copy)]
struct HitTest {
    field_index: usize,
    hit: TextInputHit,
}

#[cfg(test)]
pub(crate) mod tests;

#[cfg(all(test, not(target_os = "macos")))]
mod keyboard_tests;
