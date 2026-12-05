//! Execution of translated editing intentions against the focused field.
//!
//! Platform key bindings and menu labels stay outside this module. Callers supply
//! the controller's matching field/layout slices; commands preserve the existing
//! clipboard export, preedit ownership, focus and redraw-result contracts.

use crate::{
    graphics::Rect,
    text::{
        editor::{
            Boundary, Deletion, EditCommand, Movement, TextInput, TextInputController,
            TextInputField, TextInputLayout, VerticalDirection,
        },
        paragraph::LineEdge,
    },
};

impl TextInputController {
    /// Execute a caller-translated editing command without interpreting a key.
    /// The result requests a redraw, rather than indicating that the command was
    /// recognized: copying or an unavailable clipboard can legitimately return false.
    pub fn apply_edit_command<T>(
        &mut self,
        fields: &mut [TextInputField<T>],
        layouts: &[TextInputLayout],
        command: EditCommand,
    ) -> bool {
        self.apply_edit_command_with_viewport(fields, layouts, command, None)
    }

    /// Execute against the same focused field, with an explicit window-space
    /// visible clip for page movement. Without a clip the field's text bounds
    /// define its page. Composition and clipboard admission remain identical.
    pub fn apply_edit_command_with_viewport<T>(
        &mut self,
        fields: &mut [TextInputField<T>],
        layouts: &[TextInputLayout],
        command: EditCommand,
        viewport: Option<Rect>,
    ) -> bool {
        let Some(index) = self.focused_field else {
            // Without a focused field only a Tab-like traversal applies: it
            // enters the fields.
            return self
                .apply_focus_command(fields, command)
                .unwrap_or_default();
        };

        // Preserve the IME's ownership of navigation and deletion. Clipboard and
        // explicit selection/history actions have their existing independent
        // admission; a composition Escape clears preedit before releasing focus.
        if fields[index].input.has_active_preedit()
            && !matches!(
                command,
                EditCommand::Copy
                    | EditCommand::Cut
                    | EditCommand::Paste
                    | EditCommand::SelectAll
                    | EditCommand::DeleteSelection
                    | EditCommand::Undo
                    | EditCommand::Redo
            )
        {
            if command == EditCommand::Cancel {
                fields[index].input.clear_preedit();
                return true;
            }

            return false;
        }

        match command {
            EditCommand::Move { movement, extend } => {
                self.move_caret(fields, layouts, index, movement, extend, viewport)
            }
            EditCommand::Delete(deletion) => {
                match deletion {
                    Deletion::Backward => fields[index].input.backspace(),
                    Deletion::Forward => fields[index].input.delete_forward(),
                    Deletion::WordBackward => fields[index].input.backspace_word(),
                    Deletion::WordForward => fields[index].input.delete_word_forward(),
                }

                true
            }
            EditCommand::SelectAll => {
                fields[index].input.select_all();
                true
            }
            EditCommand::Undo => fields[index].input.undo(),
            EditCommand::Redo => fields[index].input.redo(),
            EditCommand::Copy => {
                self.copy_selection(fields, index);
                false
            }
            EditCommand::Cut => self.cut_selection(fields, index),
            EditCommand::Paste => self.paste_selection(fields, index),
            EditCommand::DeleteSelection => self.delete_selection(fields, index),
            EditCommand::Kill(boundary) => {
                let input = &fields[index].input;
                let target = if input.has_selection() {
                    input.display_caret()
                } else {
                    boundary_target(input, layouts.get(index), boundary)
                };
                let Some(target) = target else {
                    return false;
                };
                let buffer = self.engine.kill_buffer.get_or_insert_default();
                fields[index].input.kill_to(target, buffer)
            }
            EditCommand::Yank => self
                .engine
                .kill_buffer
                .as_ref()
                .is_some_and(|buffer| buffer.yank_into(&mut fields[index].input)),
            EditCommand::Transpose => fields[index].input.transpose(),
            EditCommand::Scroll(_) => false,
            EditCommand::InsertLineBreak => {
                if !fields[index].input.is_multiline() {
                    return false;
                }

                fields[index].input.insert_text("\n");
                true
            }
            EditCommand::InsertNewline if fields[index].input.is_multiline() => {
                fields[index].input.insert_text("\n");
                true
            }
            // Single-line Return, Tab-like traversal and Escape move focus the
            // same way in every engine.
            EditCommand::InsertNewline | EditCommand::NextField { .. } | EditCommand::Cancel => {
                self.apply_focus_command(fields, command)
                    .unwrap_or_default()
            }
        }
    }

    fn move_caret<T>(
        &mut self,
        fields: &mut [TextInputField<T>],
        layouts: &[TextInputLayout],
        index: usize,
        movement: Movement,
        extend: bool,
        viewport: Option<Rect>,
    ) -> bool {
        match movement {
            Movement::Left | Movement::Right => {
                let input = &mut fields[index].input;
                let paragraph = layouts
                    .get(index)
                    .and_then(|layout| layout.paragraph_for(input.text()));
                input.move_character(movement, extend, paragraph);
            }
            Movement::WordLeft | Movement::WordRight => {
                fields[index].input.move_horizontal_word(movement, extend);
            }
            Movement::Up => {
                return self.move_vertical(fields, layouts, index, VerticalDirection::Up, extend);
            }
            Movement::Down => {
                return self.move_vertical(fields, layouts, index, VerticalDirection::Down, extend);
            }
            Movement::PageUp | Movement::PageDown => {
                let Some(layout) = layouts.get(index) else {
                    return false;
                };

                let direction = if movement == Movement::PageUp {
                    VerticalDirection::Up
                } else {
                    VerticalDirection::Down
                };

                return layout.move_page(&mut fields[index].input, direction, extend, viewport);
            }
            Movement::LineStart => {
                return self.move_to_line_boundary(fields, layouts, index, LineEdge::Start, extend);
            }
            Movement::LineEnd => {
                return self.move_to_line_boundary(fields, layouts, index, LineEdge::End, extend);
            }
            Movement::UpOrStart if fields[index].input.is_multiline() => {
                return self.move_vertical(fields, layouts, index, VerticalDirection::Up, extend);
            }
            Movement::DownOrEnd if fields[index].input.is_multiline() => {
                return self.move_vertical(fields, layouts, index, VerticalDirection::Down, extend);
            }
            Movement::DocumentStart | Movement::UpOrStart => {
                fields[index].input.set_caret(0, extend)
            }
            Movement::DocumentEnd | Movement::DownOrEnd => {
                let end = fields[index].input.text().len();
                fields[index].input.set_caret(end, extend);
            }
            Movement::ParagraphStart
            | Movement::ParagraphEnd
            | Movement::ParagraphBackward
            | Movement::ParagraphForward => {
                let input = &mut fields[index].input;
                let caret = input.display_caret().unwrap_or(0);
                let paragraph = input.paragraph_at(caret);

                let target = match movement {
                    Movement::ParagraphStart => paragraph.start,
                    Movement::ParagraphEnd => paragraph.end,
                    Movement::ParagraphBackward if caret == paragraph.start && caret > 0 => {
                        input.paragraph_at(caret - 1).start
                    }
                    Movement::ParagraphBackward => paragraph.start,
                    Movement::ParagraphForward
                        if caret == paragraph.end && caret < input.text().len() =>
                    {
                        input.paragraph_at(caret + 1).end
                    }

                    Movement::ParagraphForward => paragraph.end,
                    _ => unreachable!("only paragraph boundary movements enter this branch"),
                };

                input.set_caret(target, extend);
            }
            Movement::ParagraphUp | Movement::ParagraphDown => {
                let Some(layout) = layouts.get(index) else {
                    return false;
                };

                let direction = if movement == Movement::ParagraphUp {
                    VerticalDirection::Up
                } else {
                    VerticalDirection::Down
                };

                return layout.move_paragraph(&mut fields[index].input, direction, extend);
            }
        }

        true
    }
}

fn boundary_target(
    input: &TextInput,
    layout: Option<&TextInputLayout>,
    boundary: Boundary,
) -> Option<usize> {
    match boundary {
        Boundary::LineStart => layout?.line_boundary(input, LineEdge::Start),
        Boundary::LineEnd => layout?.line_boundary(input, LineEdge::End),
        Boundary::ParagraphStart => Some(input.paragraph_at(input.display_caret()?).start),
        Boundary::ParagraphEnd => {
            let caret = input.display_caret()?;
            let end = input.paragraph_at(caret).end;
            // A second kill at a paragraph's end removes its LF, so repeating
            // Control-K can advance through paragraphs rather than getting stuck.
            Some(if caret == end && end < input.text().len() {
                end + 1
            } else {
                end
            })
        }
    }
}
