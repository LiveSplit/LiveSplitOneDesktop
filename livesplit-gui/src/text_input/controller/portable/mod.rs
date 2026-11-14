//! This crate's own editing engine, for platforms without a native text editor.
//!
//! Interprets pointer presses and drags into carets and selections (with click
//! counting), keyboard input, IME events and translated edit commands, and
//! backs the custom context menu. Clipboard ownership stays local to the
//! controller, preserving secret-field export and focused-field action
//! semantics. Logical focus and focus traversal belong to the parent module;
//! platforms with a native text editor do not compile this engine.

mod commands;
// Windows and Linux key bindings; macOS bindings have their own tests.
#[cfg(all(test, not(target_os = "macos")))]
mod keyboard_tests;
#[cfg(test)]
mod tests;

use crate::{
    ClickSettings, diagnostics,
    graphics::Point,
    input::{ElementState, Ime, ImeSurrounding, Key, KeyEvent, MouseButton, NamedKey},
    platform,
    text_input::{
        EditCommand, KillBuffer, TextInput, TextInputContextMenuAction, TextInputContextMenuState,
        TextInputController, TextInputField, TextInputLayout, editing, layout::TextInputHit,
        normalize_paste_text,
    },
    words::drag_by_units,
};
use arboard::{Clipboard, Error as ClipboardError};
use std::{cell::RefCell, ops::Range, rc::Rc, time::Instant};

/// The engine's state between events.
pub(crate) struct Engine {
    clipboard: Option<Clipboard>,
    drag_state: Option<DragState>,
    last_click: Option<ClickState>,
    // Allocated lazily for standalone controllers; application callers inject a
    // shared handle so kills can be yanked into another field or window.
    kill_buffer: Option<KillBuffer>,
    /// The focused field's input-method excerpt, rebuilt only when it may
    /// have changed: the runtime asks every frame.
    surrounding: RefCell<Option<(SurroundingKey, Rc<ImeSurrounding>)>>,
}

/// What an excerpt depends on. The revision changes with the text,
/// selection and composition; the field index, length and selection also
/// tell apart another field, or a replaced one, whose revision happens to be
/// equal.
#[derive(Clone, Copy, PartialEq, Eq)]
struct SurroundingKey {
    field: usize,
    revision: u64,
    len: usize,
    anchor: usize,
    selection: (usize, usize),
    secret: bool,
}

impl Engine {
    pub(crate) fn new() -> Self {
        Self {
            clipboard: Clipboard::new()
                .inspect_err(|error| {
                    diagnostics::report(format_args!(
                        "Cannot initialize text-input clipboard: {error}"
                    ))
                })
                .ok(),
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
            surrounding: RefCell::new(None),
        }
    }

    /// The excerpt of `input`, the focused field at index `field`, that the
    /// input method may read (see `TextInput::ime_surrounding`).
    pub(crate) fn ime_surrounding(
        &self,
        field: usize,
        input: &TextInput,
    ) -> Option<Rc<ImeSurrounding>> {
        let key = SurroundingKey {
            field,
            revision: input.revision(),
            len: input.text().len(),
            anchor: input.anchor(),
            selection: (input.selection_range().start, input.selection_range().end),
            secret: input.is_secret(),
        };
        let mut cache = self.surrounding.borrow_mut();

        if let Some((cached, surrounding)) = cache.as_ref()
            && *cached == key
        {
            return Some(surrounding.clone());
        }

        let surrounding = Rc::new(input.ime_surrounding());
        *cache = Some((key, surrounding.clone()));
        Some(surrounding)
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
            .filter(|last_click| last_click.field_index < fields);
        self.drag_state = None;
    }

    pub(crate) fn cancel_pointer(&mut self) {
        self.drag_state = None;
        self.last_click = None;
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
        platform::input::standard_edit_command(selector)
            .is_some_and(|command| self.apply_edit_command(fields, layouts, command))
    }

    pub(crate) fn context_menu_requested(&self, event: &KeyEvent) -> bool {
        platform::input::context_menu_requested(event, self.modifiers)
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
                self.engine.drag_state = None;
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
            // Only Wayland sends these, relative to the excerpt the field
            // shared. A request that cannot apply exactly is dropped whole:
            // deleting an approximation would corrupt text.
            Ime::DeleteSurrounding {
                before_bytes,
                after_bytes,
            } => match field.delete_surrounding(before_bytes, after_bytes) {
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
        let Some(clipboard) = &mut self.engine.clipboard else {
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
        match self.engine.clipboard.as_mut()?.get_text() {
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

    /// The range a double- or triple-click at `hit` selects first.
    fn unit_selection_at(
        input: &mut TextInput,
        granularity: Granularity,
        hit: TextInputHit,
    ) -> Range<usize> {
        match granularity {
            Granularity::Word => input.word_selection_at(hit.text_index, hit.affinity),
            Granularity::Paragraph => Self::paragraph_at(input, hit),
        }
    }

    /// The range a word- or paragraph-granular drag adds at `hit`.
    fn unit_at(input: &mut TextInput, granularity: Granularity, hit: TextInputHit) -> Range<usize> {
        match granularity {
            Granularity::Word => input.word_unit_at(hit.text_index, hit.affinity),
            Granularity::Paragraph => Self::paragraph_at(input, hit),
        }
    }

    fn paragraph_at(input: &TextInput, hit: TextInputHit) -> Range<usize> {
        // Newlines are masked too. Triple-click must not recover their real
        // positions from the original value, even in a multiline secret field.
        if input.is_secret_masked() {
            0..input.text().len()
        } else {
            input.line_range_at(hit.text_index)
        }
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
            self.engine.last_click = None;
            return;
        };

        let extend_existing =
            self.modifiers.shift_key() && self.focused_field == Some(hit.field_index);
        let repeated_click = self.engine.last_click.as_ref().is_some_and(|last_click| {
            last_click.field_index == hit.field_index
                && now
                    .checked_duration_since(last_click.instant)
                    .is_some_and(|elapsed| {
                        click_settings.is_repeat(elapsed, last_click.position, point)
                    })
        });
        let click_count = if repeated_click {
            self.engine
                .last_click
                .map_or(1, |last_click| last_click.count.saturating_add(1))
        } else {
            1
        };

        self.focus_field(fields, Some(hit.field_index));
        let input = &mut fields[hit.field_index].input;

        // Every press starts a drag. After a double- or triple-click the drag
        // extends by whole words or paragraphs, keeping the clicked one
        // selected, as in Blink (`SelectionController`'s granularity).
        let granularity = match click_count {
            1 => None,
            2 => Some(Granularity::Word),
            _ => Some(Granularity::Paragraph),
        };
        let selection = if let Some(granularity) = granularity {
            let initial = Self::unit_selection_at(input, granularity, hit.hit);
            input.set_selection(initial.start, initial.end);
            Selection::Units {
                granularity,
                initial,
            }
        } else {
            input.set_caret(hit.hit.text_index, extend_existing);
            Selection::Characters {
                anchor: input.anchor(),
            }
        };
        self.engine.drag_state = Some(DragState {
            field_index: hit.field_index,
            selection,
        });

        self.engine.last_click = Some(ClickState {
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
        let Some(drag_state) = self.engine.drag_state.clone() else {
            return false;
        };

        let Some(hit) = self.hit_test_in_field(fields, layouts, drag_state.field_index, point)
        else {
            return false;
        };

        let input = &mut fields[drag_state.field_index].input;
        let (anchor, focus) = match drag_state.selection {
            Selection::Characters { anchor } => (anchor, hit.hit.text_index),
            Selection::Units {
                granularity,
                initial,
            } => drag_by_units(initial, Self::unit_at(input, granularity, hit.hit)),
        };
        input.set_selection(anchor, focus);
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

#[derive(Clone)]
struct DragState {
    field_index: usize,
    selection: Selection,
}

/// How a drag extends the selection that its press made.
#[derive(Clone)]
enum Selection {
    /// From a fixed anchor to the pointer, after a single click.
    Characters { anchor: usize },
    /// By whole units, keeping the initially selected one.
    Units {
        granularity: Granularity,
        initial: Range<usize>,
    },
}

#[derive(Clone, Copy)]
enum Granularity {
    Word,
    /// A hard line of the value; soft wraps do not end it.
    Paragraph,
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
