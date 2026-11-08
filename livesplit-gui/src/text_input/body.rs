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
    platform::text_editor,
    text_input::{
        TextInput, TextInputLayout, TextInputProps, TextInputStyle,
        native::{Activity, Candidate, Frame, Geometry, Keys, Value},
        render::draw_text_input,
        utf16_to_utf8,
    },
};
use skia_safe::{Canvas, Rect};
use std::cell::{Cell, RefCell};

#[derive(Default)]
pub(crate) struct NativeBody {
    viewport: Option<Rect>,
    candidate: RefCell<Option<Candidate>>,
    painted: Cell<bool>,
}

impl NativeBody {
    /// The final visible window-space clip; the native body never extends
    /// beyond it. Without one, the field's own bounds are the visible area.
    pub(crate) fn set_viewport(&mut self, viewport: Rect) {
        self.viewport = Some(viewport);
    }

    /// The published body for the editing lease.
    pub(crate) fn candidate(&self, list_open: bool) -> Option<Candidate> {
        let mut candidate = self.candidate.borrow_mut();
        let candidate = candidate.as_mut()?;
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
    pub(crate) fn publish(
        &mut self,
        input: &TextInput,
        layout: &TextInputLayout,
        style: &TextInputStyle,
        bounds: Rect,
        keys: Keys,
    ) {
        if !text_editor::SUPPORTED {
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
            alignment: style.single_line_text_align,
            multiline: input.is_multiline(),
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

        let mut published = Candidate::new(geometry);
        published.keys = keys;
        *candidate = Some(published);
    }

    /// Hand the painted body to the window's native text host, once per frame.
    pub(crate) fn collect(&self, list_open: bool, frame: &Frame) {
        if !self.painted.replace(false) {
            return;
        }

        if let Some(candidate) = self.candidate(list_open) {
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
        input.set_text_and_reset_history(value.text.clone());
    }

    if changed || input.selection_range() != (start..end) {
        input.set_selection(start, end);
        return true;
    }

    false
}
