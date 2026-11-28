//! Logical focus among a caller's text fields, and the editing engine that
//! interprets their input.
//!
//! Callers supply fields and route events on the UI thread; rendering and menu
//! localization belong to separate inputs. This module owns which field is
//! focused, the editing token that invalidates stale native or menu edits, and
//! the focus traversal every engine shares (Tab-like traversal, a single-line
//! Return, Escape).
//!
//! Interpreting input belongs to one of two engines, selected at compile time:
//!
//! - `portable`: this crate's own editing engine, for platforms without a
//!   native text editor. It hit-tests pointer presses and drags into carets
//!   and selections, edits through keyboard input, IME events and commands,
//!   uses the clipboard and kill buffer, and backs the custom context menu.
//! - `native`: the platform's text system edits every field (see
//!   `platform::controls::text_editor`). A press here only moves focus; the native view
//!   then interprets it, and only focus traversal comes back as commands. The
//!   portable engine is not compiled at all, so no field can fall back to it.
//!
//! Each engine keeps its private state in its `Engine`, and both provide the
//! same hooks this module calls when focus moves. Engine-specific operations
//! live in `impl TextInputController` blocks inside the engine's module, so a
//! caller that uses one only compiles where that engine exists.

pub(crate) mod context_menu_labels;

#[cfg(native_text)]
mod native;
#[cfg(native_text)]
use native::Engine;
#[cfg(not(native_text))]
mod portable;
#[cfg(not(native_text))]
use portable::Engine;

use crate::{
    ClickSettings, ImeCursorArea, TextClipboard, TextDragSource,
    graphics::{Point, Rect},
    interaction::events::{ElementState, KeyEvent, ModifiersState, MouseButton},
    text::{
        editing::bindings as edit_bindings,
        editor::{EditCommand, TextInputField, TextInputLayout, editing},
    },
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

/// Input for the text body of either a standalone or a composite field.
#[derive(Clone, Copy)]
pub enum FieldPointer {
    Move(Point),
    Button {
        position: Point,
        state: ElementState,
        button: MouseButton,
        clicks: ClickSettings,
    },
}

pub struct TextInputController {
    modifiers: ModifiersState,
    cursor_position: Point,
    focused_field: Option<usize>,
    editing_focus: editing::Focus,
    engine: Engine,
}

impl Default for TextInputController {
    fn default() -> Self {
        Self::new()
    }
}

impl TextInputController {
    pub fn new() -> Self {
        Self::with_clipboard(TextClipboard::default())
    }

    /// Share the application's lazy clipboard connection. Keep an owning clone
    /// outside individual views so closing the last editor preserves a selection.
    /// Native text editors use their platform pasteboard directly.
    pub fn with_clipboard(clipboard: TextClipboard) -> Self {
        Self::with_engine(Engine::new(clipboard))
    }

    fn with_engine(engine: Engine) -> Self {
        Self {
            modifiers: ModifiersState::empty(),
            cursor_position: Point::new(0.0, 0.0),
            focused_field: Some(0),
            editing_focus: editing::Focus::default(),
            engine,
        }
    }

    /// Route the entire gesture through the selected editing engine. Hosts
    /// supply the event's drag service and visible clip; the engine decides
    /// between caret placement, extending a selection and exporting it.
    pub fn handle_pointer<T>(
        &mut self,
        fields: &mut [TextInputField<T>],
        layouts: &[TextInputLayout],
        event: FieldPointer,
        source: Option<&dyn TextDragSource>,
        viewport: Option<Rect>,
    ) -> bool {
        self.cursor_position = match event {
            FieldPointer::Move(point)
            | FieldPointer::Button {
                position: point, ..
            } => point,
        };
        self.pointer_event(fields, layouts, event, source, viewport)
    }

    pub fn focused_field(&self) -> Option<usize> {
        self.focused_field
    }

    /// Describe the currently focused field without touching native clipboard
    /// contents. The caller must clear focus before replacing its field storage.
    /// Selection/history changes reuse the lease; moving focus invalidates it.
    pub fn editing<T>(&self, fields: &[TextInputField<T>]) -> Option<editing::Context> {
        let input = &fields.get(self.focused_field?)?.input;
        Some(editing::Context::new(
            self.editing_focus.token(),
            self.engine.availability(input),
        ))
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
        let input = &fields.get(index)?.input;
        area.hint = input.ime_hint();
        area.surrounding = self.engine.ime_surrounding(input);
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
        for field in fields.iter_mut() {
            self.engine.release(field);
        }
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
        self.engine.cancel_pointer();
        self.modifiers = ModifiersState::empty();
    }

    /// Whether the retained editor needs further movement and the final
    /// release even after the pointer leaves its cell or viewport.
    pub(crate) fn captures_pointer(&self) -> bool {
        self.engine.captures_pointer()
    }

    /// Update hit testing without continuing an in-progress drag or selection.
    pub fn set_pointer_position(&mut self, position: Point) {
        self.cursor_position = position;
    }

    /// Interpret a pressed key using the same backend policy as normal editing.
    /// Widgets can augment a recognized intent without guessing platform keys.
    pub(crate) fn edit_command_for_key(&self, event: &KeyEvent) -> Option<EditCommand> {
        edit_bindings::command_for_key(event, self.modifiers)
    }

    /// Focus traversal shared by every engine: a Tab-like traversal (which
    /// also enters the fields when none is focused), Return in a single-line
    /// field, and Escape. Returns None for every other command, which belongs
    /// to the engine; Some carries whether to redraw.
    fn apply_focus_command<T>(
        &mut self,
        fields: &mut [TextInputField<T>],
        command: EditCommand,
    ) -> Option<bool> {
        let focused = self.focused_field.and_then(|index| fields.get(index));
        let single_line = focused.is_some_and(|field| !field.input.is_multiline());
        let focused = focused.is_some();

        match command {
            EditCommand::NextField { backwards } => {
                self.cycle_focus(fields, backwards, true);
                Some(true)
            }
            EditCommand::InsertNewline if single_line => {
                self.cycle_focus(fields, false, false);
                Some(true)
            }
            EditCommand::Cancel if focused => {
                self.focus_field(fields, None);
                Some(true)
            }
            _ => None,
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
            .and_then(|previous| fields.get_mut(previous))
        {
            self.engine.release(previous);

            if clear_previous_selection {
                previous.input.clear_selection();
            }
        }

        self.editing_focus.reset();
        self.focused_field = index;
        self.engine.focus_moved(fields.len());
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

    fn select_all<T>(&mut self, fields: &mut [TextInputField<T>], index: usize) -> bool {
        if fields[index].input.text().is_empty() {
            return false;
        }

        fields[index].input.select_all();
        true
    }
}

/// Controller and layout fixtures for the tests of every engine and of the
/// controls built on them.
#[cfg(test)]
pub(crate) mod fixtures {
    use crate::{
        FontContext,
        appearance::theme::{Appearance, FONT_SIZE_TEXT_BOX},
        graphics::{Rect, text::FontMgr},
        text::editor::{
            SelectionAppearance, TextInput, TextInputCaption, TextInputLayout, TextInputProps,
            controller::{Engine, TextInputController},
            render::prepare,
        },
    };

    /// A hermetic controller: no clipboard constructor or native service.
    pub(crate) fn controller_without_clipboard() -> TextInputController {
        TextInputController::with_engine(Engine::hermetic())
    }

    /// The layout of a focused 320 by 80 field, prepared without painting:
    /// painting adds nothing to it.
    pub(crate) fn layout(input: &mut TextInput) -> TextInputLayout {
        let style = Appearance::Dark.text_input_style(FONT_SIZE_TEXT_BOX);
        let props = TextInputProps {
            caption: TextInputCaption::None,
            inline_preview: None,
            trailing_text: "",
            spin_buttons: None,
            suggestion_button: false,
            status: None,
            trailing_button_width: 0.0,
            outer_rect: Rect::from_xywh(0.0, 0.0, 320.0, 80.0),
            selection: SelectionAppearance::new(true, true),
            focused: true,
            caret_visible: true,
        };
        prepare::prepare(&FontContext::new(FontMgr::new()), input, &style, props)
            .into_layout(props.outer_rect, &style)
    }
}
