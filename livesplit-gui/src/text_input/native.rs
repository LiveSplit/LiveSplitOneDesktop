//! Focus-scoped handoff between a retained field and a platform text editor.
//!
//! The widget publishes geometry and an initial value. The native editor owns
//! mutations during its lease and returns committed snapshots on the UI thread.
//! A focus token prevents an edit from reaching a remounted or refocused field.

use crate::text_input::{
    EditCommand, Movement, TextInputCaret, TextInputSingleLineAlign, editing::Token,
};
use skia_safe::{Color, Rect};
use std::{
    cell::{Cell, RefCell},
    ops::Range,
    rc::Rc,
};

/// Visible textbox bodies collected from one successfully rendered widget tree.
/// The runtime owns the scratch buffer and applies it after the tree traversal.
#[derive(Default)]
pub struct Frame(RefCell<Vec<Candidate>>);

impl Frame {
    pub(crate) fn push(&self, candidate: Candidate) {
        self.0.borrow_mut().push(candidate);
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
    pub(crate) activity: Rc<Cell<Activity>>,
    pub(crate) keys: Keys,
}

impl Candidate {
    pub(crate) fn new(geometry: Geometry) -> Self {
        Self {
            geometry,
            activity: Rc::new(Cell::new(Activity::IDLE)),
            keys: Keys::default(),
        }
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
}
