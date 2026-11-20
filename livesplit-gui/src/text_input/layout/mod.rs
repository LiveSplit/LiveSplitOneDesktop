//! Retained paragraph geometry for text-input hit testing and keyboard navigation.
//!
//! Painting supplies matching content and adornment rectangles; this module owns
//! neither editing policy nor canvas operations. Callers preserve valid UTF-8 text
//! indices and use the layout associated with the field's current displayed text.
//!
//! The geometry every engine needs (bounds, controls, the caret, the IME area)
//! lives here. Mapping points and keys to text positions belongs to the
//! portable editing engine alone and lives in `navigation`, which platforms
//! with a native text editor do not compile.

#[cfg(not(native_text))]
mod navigation;
#[cfg(not(native_text))]
pub use navigation::TextInputHit;

use crate::{
    ImeCursorArea,
    graphics::{Point, Rect, text::Paragraph},
    text_input::{
        TextInput, TextInputSpinDirection,
        geometry::{CaretPosition, caret_rect_for_display},
    },
};

// Keep leading outside the fallback caret's rectangle when a shaped glyph box is
// unavailable. Ordinary vertical movement and page reveal use the same geometry.
const FALLBACK_CARET_LINE_FRACTION: f32 = 0.9;

#[derive(Clone, Copy)]
pub(crate) struct TextInputSpinButtonLayout {
    pub(crate) decrement_rect: Rect,
    pub(crate) increment_rect: Rect,
    pub(crate) increment_enabled: bool,
    pub(crate) decrement_enabled: bool,
}

#[derive(Clone, Copy)]
struct TextInputSuggestionButtonLayout {
    rect: Rect,
}

pub(crate) struct TextInputContentLayout {
    pub bounds: Rect,
    pub origin: Point,
    pub paragraph: Paragraph,
    pub ime_cursor_area: Option<ImeCursorArea>,
}

pub struct TextInputLayout {
    outer_rect: Rect,
    text_bounds: Rect,
    text_origin: Point,
    paragraph: Paragraph,
    ime_cursor_area: Option<ImeCursorArea>,
    line_height: f32,
    caret_width: f32,
    spin_buttons: Option<TextInputSpinButtonLayout>,
    suggestion_button: Option<TextInputSuggestionButtonLayout>,
    status: Option<Rect>,
    pointer_area: Rect,
}

/// Where a field's controls are, beside its text.
pub(crate) struct TextInputControlsLayout {
    pub spin_buttons: Option<TextInputSpinButtonLayout>,
    pub suggestion_button: Option<Rect>,
    /// The status mark, in the suggestion button's slot instead of it.
    pub status: Option<Rect>,
    /// Where a press belongs to the text body (see [`TextInputLayout::pointer_area`]).
    pub pointer_area: Rect,
}

impl TextInputLayout {
    pub(crate) fn new(
        outer_rect: Rect,
        content: TextInputContentLayout,
        line_height: f32,
        caret_width: f32,
        controls: TextInputControlsLayout,
    ) -> Self {
        let TextInputContentLayout {
            bounds: text_bounds,
            origin: text_origin,
            paragraph,
            ime_cursor_area,
        } = content;
        let TextInputControlsLayout {
            spin_buttons,
            suggestion_button,
            status,
            pointer_area,
        } = controls;
        Self {
            outer_rect,
            text_bounds,
            text_origin,
            paragraph,
            ime_cursor_area,
            line_height,
            caret_width,
            spin_buttons,
            suggestion_button: suggestion_button
                .map(|rect| TextInputSuggestionButtonLayout { rect }),
            status,
            pointer_area,
        }
    }

    pub fn contains(&self, point: Point) -> bool {
        point.x >= self.outer_rect.left
            && point.x <= self.outer_rect.right
            && point.y >= self.outer_rect.top
            && point.y <= self.outer_rect.bottom
    }

    pub fn ime_cursor_area(&self) -> Option<ImeCursorArea> {
        // Layout areas carry no excerpt, so the clone copies no text.
        self.ime_cursor_area.clone()
    }

    pub(crate) fn text_bounds(&self) -> Rect {
        self.text_bounds
    }

    /// Where a press belongs to the text body: the field without its spin,
    /// suggestion and trailing button sections.
    pub(crate) fn pointer_area(&self) -> Rect {
        self.pointer_area
    }

    pub(crate) fn text_baseline(&self) -> f32 {
        self.text_origin.y + self.paragraph.alphabetic_baseline()
    }

    pub(crate) fn text_advance(&self) -> f32 {
        self.paragraph.longest_line()
    }

    pub fn spin_hit_test(&self, point: Point) -> Option<TextInputSpinDirection> {
        let spin_buttons = self.spin_buttons?;

        if spin_buttons.decrement_enabled
            && point.x >= spin_buttons.decrement_rect.left
            && point.x <= spin_buttons.decrement_rect.right
            && point.y >= spin_buttons.decrement_rect.top
            && point.y <= spin_buttons.decrement_rect.bottom
        {
            return Some(TextInputSpinDirection::Decrement);
        }

        if spin_buttons.increment_enabled
            && point.x >= spin_buttons.increment_rect.left
            && point.x <= spin_buttons.increment_rect.right
            && point.y >= spin_buttons.increment_rect.top
            && point.y <= spin_buttons.increment_rect.bottom
        {
            return Some(TextInputSpinDirection::Increment);
        }

        None
    }

    pub fn suggestion_button_hit_test(&self, point: Point) -> bool {
        let Some(button) = self.suggestion_button else {
            return false;
        };

        point.x >= button.rect.left
            && point.x <= button.rect.right
            && point.y >= button.rect.top
            && point.y <= button.rect.bottom
    }

    pub(crate) fn spin_button_layout(&self) -> Option<TextInputSpinButtonLayout> {
        self.spin_buttons
    }

    pub(crate) fn suggestion_button_rect(&self) -> Option<Rect> {
        self.suggestion_button.map(|button| button.rect)
    }

    /// Where the status mark is drawn in place of the suggestion button.
    pub(crate) fn status_rect(&self) -> Option<Rect> {
        self.status
    }
    /// Current caret geometry from the retained paragraph, before another paint.
    /// Page movement changes selection only, so this layout still matches text.
    pub(crate) fn caret_rect(&self, input: &TextInput) -> Option<Rect> {
        self.caret_rect_with_height(input, self.line_height * FALLBACK_CARET_LINE_FRACTION)
    }

    fn caret_rect_with_height(&self, input: &TextInput, fallback_height: f32) -> Option<Rect> {
        let display_text = input.display_text();
        Some(
            caret_rect_for_display(
                &self.paragraph,
                &display_text,
                CaretPosition {
                    offset: input.display_caret()?,
                    affinity: input.caret_affinity(),
                },
                fallback_height,
                self.caret_width,
            )
            .with_offset(self.text_origin),
        )
    }
}
