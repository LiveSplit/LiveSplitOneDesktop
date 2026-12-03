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

pub(crate) mod paragraph;

pub(crate) mod geometry;
#[cfg(not(native_text))]
mod navigation;
#[cfg(not(native_text))]
pub use navigation::TextInputHit;

use crate::{
    ImeCursorArea,
    graphics::{Point, Rect, text::Paragraph},
    text::{
        editor::{TextInput, TextInputSpinDirection},
        paragraph::{CaretPosition, caret_rect_for_display},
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

/// Shaping inputs that do not already appear in the painted bounds, origin
/// or field revision. Paint-only changes such as caret blinking do not affect
/// the rectangle of a document range.
#[cfg(not(native_text))]
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct TextMetrics {
    pub(crate) font_size: f32,
    pub(crate) families: &'static [&'static str],
    pub(crate) spacing: crate::appearance::styles::NumberSpacing,
    pub(crate) locale_generation: u64,
}

#[cfg(not(native_text))]
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct RangeLayout {
    bounds: Rect,
    origin: Point,
    wrap_width: f32,
    metrics: TextMetrics,
    line_height: f32,
    caret_width: f32,
    viewport: Option<Rect>,
}

#[cfg(not(native_text))]
impl RangeLayout {
    /// Scrolling and clipping translate existing paragraph-local boxes. Only
    /// these inputs can change shaping for the same editor revision.
    pub(crate) fn same_shaping(self, other: Self) -> bool {
        self.wrap_width == other.wrap_width
            && self.metrics == other.metrics
            && self.line_height == other.line_height
    }
}

/// Text appearance from the same paint as the geometry. A theme change can
/// update the colors without invalidating the paragraph's character boxes.
#[cfg(not(native_text))]
pub(crate) struct FieldFormat {
    pub(crate) language: std::rc::Rc<str>,
    pub(crate) font: crate::text::accessible::Font,
    pub(crate) fill: crate::graphics::Color,
    pub(crate) align: accesskit::TextAlign,
}

pub(crate) struct TextInputContentLayout {
    pub bounds: Rect,
    pub origin: Point,
    pub paragraph: Paragraph,
    #[cfg(not(native_text))]
    pub metrics: TextMetrics,
    #[cfg(not(native_text))]
    pub format: FieldFormat,
    pub ime_cursor_area: Option<ImeCursorArea>,
}

pub struct TextInputLayout {
    outer_rect: Rect,
    text_bounds: Rect,
    text_origin: Point,
    paragraph: Paragraph,
    #[cfg(not(native_text))]
    metrics: TextMetrics,
    #[cfg(not(native_text))]
    pub(crate) format: FieldFormat,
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
    /// Bounds of the status mark when the field reports background work.
    pub status: Option<Rect>,
    /// Where a press belongs to the text body (see [`TextInputLayout::pointer_area`]).
    pub pointer_area: Rect,
}

impl TextInputLayout {
    #[cfg(not(native_text))]
    pub(crate) fn selected_text<'a>(
        &'a self,
        input: &'a TextInput,
    ) -> Option<crate::text::drag_preview::SelectedText<'a>> {
        // Never export a password or transient IME composition. In either
        // case the displayed glyphs can differ from the committed text.
        if input.is_secret() || input.has_active_preedit() || !input.has_selection() {
            return None;
        }
        Some(crate::text::drag_preview::SelectedText {
            paragraph: &self.paragraph,
            text: input.text(),
            range: input.selection_range(),
            origin: self.text_origin,
            clip: self.text_bounds,
        })
    }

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
            #[cfg(not(native_text))]
            metrics,
            #[cfg(not(native_text))]
            format,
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
            #[cfg(not(native_text))]
            metrics,
            #[cfg(not(native_text))]
            format,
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
        self.outer_rect.contains_point_inclusive(point)
    }

    pub fn ime_cursor_area(&self) -> Option<ImeCursorArea> {
        // Layout areas carry no excerpt, so the clone copies no text.
        self.ime_cursor_area.clone()
    }

    /// The published document measures against the positioned paragraph from
    /// the last matching paint. A field moved before repaint has no valid boxes.
    #[cfg(not(native_text))]
    pub(crate) fn document_paragraph(&self, bounds: Rect) -> Option<(&Paragraph, Point)> {
        (self.outer_rect == bounds).then_some((&self.paragraph, self.text_origin))
    }

    /// Compare the inputs to range geometry without walking the paragraph.
    #[cfg(not(native_text))]
    pub(crate) fn range_layout(&self, viewport: Option<Rect>) -> RangeLayout {
        RangeLayout {
            bounds: self.text_bounds,
            origin: self.text_origin,
            wrap_width: self.paragraph.max_width(),
            metrics: self.metrics,
            line_height: self.line_height,
            caret_width: self.caret_width,
            viewport,
        }
    }

    /// Bounds of a UTF-16 range in the exact paragraph drawn in the field.
    /// Callers exclude secrets and match the layout and displayed text revisions.
    #[cfg(win32_backend)]
    pub(crate) fn range_bounds(
        &self,
        input: &TextInput,
        range: std::ops::Range<usize>,
        viewport: Option<Rect>,
    ) -> (Rect, bool) {
        use crate::graphics::text::{RectHeightStyle, RectWidthStyle};
        let mut clip = self.text_bounds;
        if let Some(viewport) = viewport
            && !clip.intersect(viewport)
        {
            return (Rect::new_empty(), true);
        }
        if range.is_empty() {
            let text = input.display_text();
            let at = crate::text::boundaries::utf16_to_utf8(&text, range.start);
            let caret = caret_rect_for_display(
                &self.paragraph,
                &text,
                CaretPosition::downstream(at),
                self.line_height * FALLBACK_CARET_LINE_FRACTION,
                self.caret_width,
            )
            .with_offset(self.text_origin);
            let mut visible = caret;
            if !visible.intersect(clip) {
                return (Rect::new_empty(), true);
            }
            return (visible, visible != caret);
        }
        let mut bounds = Rect::new_empty();
        let mut clipped = false;
        for glyphs in
            self.paragraph
                .get_rects_for_range(range, RectHeightStyle::Tight, RectWidthStyle::Tight)
        {
            let rect = glyphs.rect.with_offset(self.text_origin);
            let mut visible = rect;
            if visible.intersect(clip) {
                bounds.join(visible);
                clipped |= visible != rect;
            } else {
                clipped = true;
            }
        }
        (bounds, clipped)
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
            && spin_buttons.decrement_rect.contains_point_inclusive(point)
        {
            return Some(TextInputSpinDirection::Decrement);
        }

        if spin_buttons.increment_enabled
            && spin_buttons.increment_rect.contains_point_inclusive(point)
        {
            return Some(TextInputSpinDirection::Increment);
        }

        None
    }

    pub fn suggestion_button_hit_test(&self, point: Point) -> bool {
        let Some(button) = self.suggestion_button else {
            return false;
        };

        button.rect.contains_point_inclusive(point)
    }

    pub(crate) fn spin_button_layout(&self) -> Option<TextInputSpinButtonLayout> {
        self.spin_buttons
    }

    pub(crate) fn suggestion_button_rect(&self) -> Option<Rect> {
        self.suggestion_button.map(|button| button.rect)
    }

    /// Where the status mark is drawn, independently of the suggestion button.
    pub(crate) fn status_rect(&self) -> Option<Rect> {
        self.status
    }

    pub(crate) fn status_hit_test(&self, point: Point) -> bool {
        self.status.is_some_and(|rect| rect.contains(point))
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
