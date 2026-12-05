//! One text field's body: how its text is presented and edited natively.
//!
//! Every editable field in the GUI, whether it belongs to the text-input
//! widget or to a composite control such as the color picker's channel row,
//! owns one [`NativeBody`]. It paints the field (with native text editing the
//! painter leaves the text itself to the native view), publishes the painted
//! body to the window's native text host, and projects values the native
//! editor commits back into the field. Keeping this in one
//! place means every field gets the same native text, caret and editing
//! behavior; a control cannot silently fall back to a different body.
//!
//! This module owns no native views, focus policy or controller state. Callers
//! still decide focus and route the published candidate through their editing
//! context, and they must paint before publishing, so a native body is only
//! ever shown for a frame that actually rendered successfully.

use crate::{
    FontContext,
    graphics::{Canvas, Rect},
    text::{
        boundaries::{utf8_to_utf16, utf16_to_utf8},
        editor::{
            TextInput, TextInputLayout, TextInputProps, TextInputStyle,
            accessibility::{EditorDocument, FieldDocument},
            editing::Token,
            native::{Activity, Candidate, Edit, EditTarget, Frame, Geometry, Keys, Value},
            render::draw_text_input,
        },
    },
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

pub(crate) struct NativeBody {
    pub(crate) document: EditorDocument,
    enabled: bool,
    viewport: Option<Rect>,
    candidate: RefCell<Option<Candidate>>,
    seed_revision: Cell<Option<u64>>,
    painted: Cell<bool>,
}

impl NativeBody {
    /// Bind a native value either to this field's focus lease or to the
    /// exact mounted source of a completed drop.
    pub(crate) fn project_edit(
        &self,
        input: &mut TextInput,
        focused: Option<&Token>,
        edit: &Edit,
    ) -> bool {
        if let EditTarget::DragSource { body, before } = &edit.target
            && (!self.candidate.borrow().as_ref().is_some_and(|candidate| {
                std::ptr::eq(Rc::as_ptr(&candidate.activity), body.as_ptr())
            }) || input.text() != before)
        {
            return false;
        }
        #[cfg(win32_backend)]
        if matches!(edit.target, EditTarget::Retained(_)) {
            return edit.target.admits_focus(focused);
        }
        edit.target.admits_focus(focused)
            && edit
                .value
                .as_ref()
                .is_some_and(|value| project_value(input, value))
    }

    /// Bind the editor selected by the control before its first paint. A
    /// retained-only field skips publication and never creates a native seed.
    pub(crate) fn bind(enabled: bool) -> Self {
        Self {
            document: EditorDocument::default(),
            enabled,
            viewport: None,
            candidate: RefCell::default(),
            seed_revision: Cell::default(),
            painted: Cell::default(),
        }
    }

    /// The final visible window-space clip; the native body never extends
    /// beyond it. Without one, the field's own bounds are the visible area.
    pub(crate) fn set_viewport(&mut self, viewport: Rect) {
        self.viewport = Some(viewport);
    }

    /// The published body for the editing lease, with a fresh value snapshot
    /// when the field changed since the last one.
    pub(crate) fn candidate(&self, input: &TextInput, list_open: bool) -> Option<Candidate> {
        let mut candidate = self.candidate.borrow_mut();
        let candidate = candidate.as_mut()?;
        let revision = Some(input.revision());
        if self.seed_revision.replace(revision) != revision {
            candidate.set_value(value(input), input.history_resets());
        }
        candidate.keys.list_open = list_open;
        Some(candidate.clone())
    }

    pub(crate) fn active(&self) -> bool {
        self.activity().is_editing()
    }

    pub(crate) fn composing(&self) -> bool {
        self.activity().is_composing()
    }

    fn activity(&self) -> Activity {
        self.candidate
            .borrow()
            .as_ref()
            .map_or(Activity::IDLE, |candidate| candidate.activity.get())
    }

    /// Paint the field and publish its body, for callers that can lend the
    /// input and this body together.
    pub(crate) fn draw(
        &mut self,
        canvas: &Canvas,
        fonts: &FontContext,
        input: &mut TextInput,
        style: &TextInputStyle,
        props: TextInputProps<'_>,
        keys: Keys,
    ) -> TextInputLayout {
        let layout = draw_text_input(canvas, fonts, input, style, props);
        self.publish(input, &layout, style, props.outer_rect, keys);
        layout
    }

    /// Publish the body of the frame just painted from `layout`.
    fn publish(
        &mut self,
        input: &TextInput,
        layout: &TextInputLayout,
        style: &TextInputStyle,
        bounds: Rect,
        keys: Keys,
    ) {
        self.document
            .painted(&input.document_owner, input.revision());
        if !self.enabled {
            self.candidate.get_mut().take();
            return;
        }

        let viewport = self.viewport.unwrap_or(bounds);
        let mut visible = layout.text_bounds();
        if !visible.intersect(viewport) && !self.active() {
            self.candidate.get_mut().take();
            return;
        }

        let geometry = Geometry {
            text: layout.text_bounds(),
            pointer: layout.pointer_area(),
            status: layout.status_rect(),
            viewport,
            color: if style.invalid {
                style.colors.invalid_text
            } else {
                style.colors.text
            },
            font_size: style.text_font_size,
            baseline: layout.text_baseline(),
            advance: layout.text_advance(),
            caret_width: style.caret_width,
            fonts: style.font_families,
            number_spacing: style.content.number_spacing(),
            alignment: style.content.alignment(),
            multiline: input.is_multiline(),
            direction: input.writing_direction(),
            secret: input.is_secret() && !input.is_secret_visible(),
            caret: style.effective_caret(),
            line_height: style.line_height(),
        };

        self.painted.set(true);
        let candidate = self.candidate.get_mut();
        if let Some(candidate) = candidate {
            candidate.geometry = geometry;
            candidate.keys = keys;
            return;
        }

        self.seed_revision.set(Some(input.revision()));
        let mut published = Candidate::new(geometry, value(input), input.history_resets());
        published.keys = keys;
        *candidate = Some(published);
    }

    /// Hand the painted body to the window's native text host, once per frame.
    pub(crate) fn collect(&self, input: &TextInput, list_open: bool, frame: &Frame) {
        if !self.painted.replace(false) {
            return;
        }

        if let Some(candidate) = self.candidate(input, list_open) {
            frame.push(candidate);
        }
    }
}

/// Apply a value the native editor committed. Returns whether the text or
/// selection changed. Callers first check that the edit targets this field.
pub(crate) fn project_value(input: &mut TextInput, value: &Value) -> bool {
    let start = utf16_to_utf8(&value.text, value.selection.start);
    let end = utf16_to_utf8(&value.text, value.selection.end);
    let changed = input.text() != value.text;
    if changed {
        // AppKit holds the undo transaction and composition. Recording the
        // projected snapshot as another undo action creates a second stack.
        input.set_committed_text(value.text.clone());
    }

    let selection_changed =
        input.selection_range() != (start..end) || input.additional_ranges() != value.additional;
    if changed || selection_changed {
        input.set_selection(start, end);
        input.set_additional_ranges(&value.additional);
    }
    changed || selection_changed
}

fn value(input: &TextInput) -> Value {
    let text = input.text();
    let selection = input.selection_range();
    Value {
        text: text.to_owned(),
        selection: utf8_to_utf16(text, selection.start)..utf8_to_utf16(text, selection.end),
        additional: input.additional_ranges().to_vec(),
    }
}

#[cfg(test)]
mod tests {
    use crate::text::editor::{TextInput, body::project_value, native::Value};

    #[test]
    fn native_ranges_survive_a_round_trip_and_clear_on_explicit_selection() {
        let mut input = TextInput::new("abc אבג def".into(), false);
        let seed = Value {
            text: input.text().to_owned(),
            selection: 2..4,
            additional: vec![5..7, 8..9],
        };
        assert!(project_value(&mut input, &seed));
        assert!(!project_value(&mut input, &seed));
        let next = super::value(&input);
        assert_eq!(next.selection, seed.selection);
        assert_eq!(next.additional, seed.additional);
        let revision = input.revision();
        input.set_selection(2, 4);
        assert!(super::value(&input).additional.is_empty());
        assert_ne!(input.revision(), revision);
    }

    #[test]
    fn committed_values_keep_the_history_but_deliberate_resets_discard_it() {
        let mut input = TextInput::new("a".into(), false);
        let resets = input.history_resets();

        // The native editor keeps the undo history of what it committed.
        assert!(project_value(
            &mut input,
            &Value {
                text: "ab".into(),
                selection: 2..2,
                additional: Vec::new(),
            },
        ));
        assert_eq!(input.text(), "ab");
        assert_eq!(input.history_resets(), resets);

        // An application replacing the value discards that history too.
        input.set_text_and_reset_history("c".into());
        assert_ne!(input.history_resets(), resets);
    }
}
