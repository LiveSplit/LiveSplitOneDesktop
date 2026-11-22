//! Focus-scoped handoff between a retained field and a platform text editor.
//!
//! The widget publishes geometry and an initial value. The native editor owns
//! mutations during its lease and returns committed snapshots on the UI thread.
//! A focus token prevents an edit from reaching a remounted or refocused field.

use crate::{
    graphics::{Color, Rect},
    text::editor::{
        EditCommand, Movement, NumberSpacing, TextInputCaret, TextInputSingleLineAlign,
        editing::Token,
    },
};
use std::{
    cell::{Cell, RefCell},
    ops::Range,
    rc::Rc,
};

/// The text-body presentation pass after a painted frame, handed to window
/// content.
///
/// Content forwards [`Self::event`] to its root widget and ignores the result:
/// the pass only collects geometry, carries no input and must not trigger any
/// application synchronization, which would otherwise run on every paint.
#[derive(Clone, Copy)]
pub struct NativeTextBodies<'a>(pub(crate) &'a Frame);

impl<'a> NativeTextBodies<'a> {
    /// The event that lets each painted text field publish its body.
    pub fn event(self) -> crate::widgets::Event<'a> {
        crate::widgets::Event::PresentNativeText(self.0)
    }
}

/// Visible textbox bodies collected from one successfully rendered widget tree.
/// The runtime owns the scratch buffer and applies it after the tree traversal.
#[derive(Default)]
pub struct Frame(RefCell<Vec<Candidate>>);

impl Frame {
    pub(crate) fn push(&self, candidate: Candidate) {
        self.0.borrow_mut().push(candidate);
    }

    pub(crate) fn projections(&mut self) -> &mut Vec<Candidate> {
        self.0.get_mut()
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Geometry {
    pub(crate) text: Rect,
    /// Where a press belongs to the native body (the field without its
    /// controls), so a press on the padding or label also reaches the native
    /// view and places its caret. Clipped by `viewport` like the text.
    pub(crate) pointer: Rect,
    pub(crate) viewport: Rect,
    pub(crate) color: Color,
    pub(crate) font_size: f32,
    pub(crate) baseline: f32,
    pub(crate) advance: f32,
    pub(crate) caret_width: f32,
    pub(crate) fonts: &'static [&'static str],
    /// The digits' widths, which the native font must match so a focused
    /// field's numbers do not change width when the platform takes over.
    pub(crate) number_spacing: NumberSpacing,
    pub(crate) alignment: TextInputSingleLineAlign,
    /// Wrapping text that fills `text` from its top, rather than one line
    /// aligned to `baseline`. Multi-line fields grow with their content, so
    /// the native view never scrolls; an enclosing viewport scrolls the field.
    pub(crate) multiline: bool,
    /// A masked secret, edited by the platform's password control. A revealed
    /// secret is plain text and uses the ordinary body.
    pub(crate) secret: bool,
    /// The caret's color, already resolved for the error state: a rejected
    /// value draws its caret in `color`, the error color, like its text.
    pub(crate) caret: TextInputCaret,
    /// Logical distance between multi-line baselines. The retained layout
    /// sized the field with it, so native lines must use the same spacing.
    pub(crate) line_height: f32,
}

#[derive(Clone)]
pub(crate) struct Candidate {
    pub(crate) geometry: Geometry,
    /// The field's value when the lease began or last changed underneath it,
    /// which a native editor starts from.
    #[cfg_attr(
        not(native_text),
        allow(dead_code, reason = "only a native text editor reads the seed")
    )]
    pub(crate) seed: Rc<Value>,
    /// The field's history reset count with that seed. A change tells the
    /// native editor to discard its undo history with the old value.
    #[cfg_attr(
        not(native_text),
        allow(dead_code, reason = "only a native text editor keeps history")
    )]
    pub(crate) history: u64,
    pub(crate) activity: Rc<Cell<Activity>>,
    pub(crate) keys: Keys,
}

impl Candidate {
    pub(crate) fn new(geometry: Geometry, seed: Value, history: u64) -> Self {
        Self {
            geometry,
            seed: Rc::new(seed),
            history,
            activity: Rc::new(Cell::new(Activity::IDLE)),
            keys: Keys::default(),
        }
    }

    pub(crate) fn set_value(&mut self, value: Value, history: u64) {
        self.seed = Rc::new(value);
        self.history = history;
    }
}

/// Whether the field's native view holds the editing lease, and whether an
/// input method is composing in it. Whether a native view is mounted at all
/// does not matter to the field: with native text editing every visible
/// field has one, and the retained painter never draws the text.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Activity {
    composing: Option<bool>,
}

impl Activity {
    /// No editing lease.
    pub(crate) const IDLE: Self = Self { composing: None };

    #[cfg(native_text)]
    pub(crate) const fn attached(composing: bool) -> Self {
        Self {
            composing: Some(composing),
        }
    }

    pub(crate) fn is_editing(self) -> bool {
        self.composing.is_some()
    }

    pub(crate) fn is_composing(self) -> bool {
        self.composing == Some(true)
    }
}

#[derive(Clone, Copy, Default, PartialEq)]
pub(crate) struct Keys {
    pub(crate) inline: bool,
    pub(crate) choices: bool,
    pub(crate) list_open: bool,
    pub(crate) grid: bool,
}

#[cfg(any(native_text, test))]
impl Keys {
    pub(crate) fn widget_command(self, command: EditCommand) -> bool {
        match command {
            EditCommand::NextField { .. }
            | EditCommand::InsertNewline
            | EditCommand::Cancel
            | EditCommand::Scroll(_) => true,
            EditCommand::Move {
                movement: Movement::Up | Movement::UpOrStart,
                extend: false,
            } => self.grid || self.list_open,
            command if crate::platform::input::popup::opens_suggestions(command) => {
                self.grid || self.choices
            }
            command => self.inline && completion_movement(command).is_some(),
        }
    }
}

pub(crate) fn completion_movement(command: EditCommand) -> Option<Movement> {
    let EditCommand::Move {
        movement,
        extend: false,
    } = command
    else {
        return None;
    };

    matches!(
        movement,
        Movement::Right
            | Movement::WordRight
            | Movement::LineEnd
            | Movement::DocumentEnd
            | Movement::ParagraphEnd
            | Movement::ParagraphForward
            | Movement::ParagraphDown
    )
    .then_some(movement)
}

pub(crate) struct Value {
    pub(crate) text: String,
    /// Selection measured in the native text system's UTF-16 code units.
    pub(crate) selection: Range<usize>,
}

/// A native edit is projected through the same focused widget path as other
/// input. Text is delivered only after the input method commits it.
pub struct Edit {
    pub(crate) target: Token,
    pub(crate) value: Option<Value>,
    pub(crate) command: Option<Command>,
    /// The field changed while an input method composes in it, so there is no
    /// committed value yet. Popups that dismiss on owner composition (such as
    /// a suggestion list) close, as they do for the root input method.
    pub(crate) composing: bool,
    /// A composition began or ended with this edit. The widget hides its
    /// placeholder and suggestion preview while composing, so the field must
    /// repaint even when no committed value changed.
    pub(crate) composition_changed: bool,
}

#[derive(Debug)]
pub(crate) struct Command {
    pub(crate) edit: EditCommand,
    pub(crate) repeat: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_commands_keep_selection_and_typing_in_the_field() {
        let keys = Keys {
            inline: true,
            choices: true,
            ..Keys::default()
        };
        let right = EditCommand::Move {
            movement: Movement::Right,
            extend: false,
        };
        let select_right = EditCommand::Move {
            movement: Movement::Right,
            extend: true,
        };
        let up = EditCommand::Move {
            movement: Movement::UpOrStart,
            extend: false,
        };
        let down = EditCommand::Move {
            movement: Movement::DownOrEnd,
            extend: false,
        };

        assert!(keys.widget_command(right));
        assert!(keys.widget_command(down));
        assert!(!keys.widget_command(select_right));
        assert!(!keys.widget_command(EditCommand::Paste));
        assert!(!keys.widget_command(up));
        assert!(
            Keys {
                list_open: true,
                ..keys
            }
            .widget_command(up)
        );
        assert!(
            Keys {
                grid: true,
                ..Keys::default()
            }
            .widget_command(up)
        );
        assert!(!Keys::default().widget_command(right));
    }
}
