//! One text-input frame's shaping, scroll adjustment and explicit geometry.
//!
//! Preparation owns no canvas or native effects. It moves the existing display
//! buffer and paragraphs into one frame without cloning them or adding shaping
//! passes. Label paragraphs live through preparation instead of being dropped
//! immediately after painting; all temporary adornments are released this frame.
//! Callers paint and retain the resulting paragraph against the same input/style.

#[cfg(not(native_text))]
use crate::text::{
    accessible::Font,
    editor::layout::{FieldFormat, TextMetrics},
};
use crate::{
    FontContext, ImeCursorArea,
    graphics::{
        Color, Point, Rect,
        text::{ParagraphStyle, TextDirection, TextStyle},
    },
    interaction::events::ImeHint,
    text::{
        editor::{
            TextInput, TextInputLayout, TextInputProps, TextInputStatusMark, TextInputStyle,
            layout::{
                TextInputContentLayout, TextInputControlsLayout, TextInputSpinButtonLayout,
                geometry::{
                    CaptionStatus, LABEL_TO_TEXT_GAP, MIN_CONTROL_WIDTH, adjust_single_line_scroll,
                    align_secret_editing_rect, aligned_single_line_text_x, offset_rect,
                    sanitized_paragraph_width, secret_text_origin_y, snap_caret_rect_horizontally,
                    suggestion_slot_width, trailing_slot,
                },
                paragraph::{Run, build_paragraph, field_alignment, make_text_style},
            },
            render::glyphs,
        },
        paragraph::{CaretPosition, Paragraph, caret_rect, caret_rect_for_range, horizontal},
    },
};
use std::ops::Range;
#[cfg(not(native_text))]
use std::rc::Rc;

// Logical pixels between a numeric stepper and the value it edits.
const SPIN_BUTTON_GAP: f32 = 6.0;

pub(crate) struct PositionedParagraph {
    pub(crate) paragraph: Paragraph,
    pub(crate) origin: Point,
}

pub(crate) struct ShapedText {
    pub(crate) paragraph: Paragraph,
    pub(crate) display_text: String,
    preedit_display_range: Option<Range<usize>>,
    preedit_cursor_range: Option<Range<usize>>,
}

pub(crate) struct TextGeometry {
    pub(crate) bounds: Rect,
    visible_bounds: Rect,
    pub(crate) origin: Point,
    pub(crate) secret_line_bounds: Option<Rect>,
    pub(crate) clip: Option<Rect>,
}

pub(crate) struct Adornments {
    pub(crate) label: Option<PositionedParagraph>,
    pub(crate) trailing_text: Option<PositionedParagraph>,
    pub(crate) spin_buttons: Option<TextInputSpinButtonLayout>,
    pub(crate) suggestion_button: Option<Rect>,
    /// The status and its own paint, hover and accessibility bounds.
    pub(crate) status: Option<(Rect, TextInputStatusMark)>,
    /// The part of the field where a press belongs to the text body rather
    /// than to one of its controls (spin sections, the suggestion button or a
    /// caller-owned trailing button). It includes the label and padding, so a
    /// press anywhere on the body places the caret, as in a platform field.
    pub(crate) pointer_area: Rect,
}

pub(crate) enum TextPaint {
    Empty,
    Text {
        inline_preview: Option<PositionedParagraph>,
    },
    Placeholder(PositionedParagraph),
}

/// Where the caret sits. Whether it is painted (focus, blink, selection and
/// composition state) is the painter's decision, not layout.
pub(crate) struct PreparedCaret {
    pub(crate) rect: Rect,
    hint: ImeHint,
}

impl PreparedCaret {
    /// The input method's cursor area: the caret's rectangle, at least one
    /// logical pixel in each direction.
    fn area(&self) -> ImeCursorArea {
        ImeCursorArea {
            position: Point::new(self.rect.left, self.rect.top),
            hint: self.hint,
            // The controller adds the model's current excerpt.
            surrounding: None,
            size: (
                self.rect.width().ceil().max(1.0),
                self.rect.height().ceil().max(1.0),
            ),
        }
    }
}

pub(crate) struct PreparedTextInput {
    #[cfg(not(native_text))]
    locale_generation: u64,
    #[cfg(not(native_text))]
    language: Rc<str>,
    pub(crate) text: ShapedText,
    pub(crate) geometry: TextGeometry,
    pub(crate) adornments: Adornments,
    pub(crate) paint: TextPaint,
    pub(crate) caret: Option<PreparedCaret>,
}

impl PreparedTextInput {
    /// Retain the same shaped paragraph for painting and pointer interpretation.
    /// A caller that needs fresh hit geometry without presenting a frame can
    /// consume preparation directly, with no bitmap allocation or native calls.
    pub(crate) fn into_layout(self, outer_rect: Rect, style: &TextInputStyle) -> TextInputLayout {
        TextInputLayout::new(
            outer_rect,
            TextInputContentLayout {
                bounds: self.geometry.bounds,
                origin: self.geometry.origin,
                paragraph: self.text.paragraph,
                #[cfg(not(native_text))]
                metrics: TextMetrics {
                    font_size: style.text_font_size,
                    families: style.font_families,
                    spacing: style.content.number_spacing(),
                    locale_generation: self.locale_generation,
                },
                #[cfg(not(native_text))]
                format: FieldFormat {
                    language: self.language,
                    font: Font {
                        families: style.font_families,
                        size: style.text_font_size,
                        foreground: if style.invalid {
                            style.colors.invalid_text
                        } else {
                            style.colors.text
                        },
                        bold: false,
                        italic: false,
                    },
                    fill: style.colors.fill,
                    align: style.content.alignment(),
                },
                display_text: self.text.display_text,
                ime_cursor_area: self.caret.map(|caret| caret.area()),
            },
            style.line_height(),
            style.caret_width,
            TextInputControlsLayout {
                spin_buttons: self.adornments.spin_buttons,
                suggestion_button: self.adornments.suggestion_button,
                status: self.adornments.status.map(|(rect, _)| rect),
                pointer_area: self.adornments.pointer_area,
            },
        )
    }
}

struct AdornmentLayout {
    bounds: Rect,
    visible_bounds: Rect,
    adornments: Adornments,
}

pub(crate) fn prepare(
    fonts: &FontContext,
    input: &mut TextInput,
    style: &TextInputStyle,
    props: TextInputProps<'_>,
) -> PreparedTextInput {
    let layout = prepare_adornments(fonts, input, style, props);
    let (mut text, inline_preview) = shape_text(fonts, input, style, props, layout.bounds);

    let geometry = position_text(
        input,
        style,
        props,
        &mut text,
        layout.bounds,
        layout.visible_bounds,
    );

    let paint = prepare_text_paint(fonts, input, style, props, &text, &geometry, inline_preview);
    let caret = prepare_caret(input, style, &text, &geometry);
    PreparedTextInput {
        #[cfg(not(native_text))]
        locale_generation: fonts.locale_generation(),
        #[cfg(not(native_text))]
        language: fonts.locale(),
        text,
        geometry,
        adornments: layout.adornments,
        paint,
        caret,
    }
}

// Keep inset precedence and control bounds together: suffixes, spinner sections,
// suggestions and caller-owned buttons reserve different portions of the same row.
// Focus-border width deliberately never participates in this placement calculation.
fn prepare_adornments(
    fonts: &FontContext,
    input: &TextInput,
    style: &TextInputStyle,
    props: TextInputProps<'_>,
) -> AdornmentLayout {
    let label_origin = Point::new(
        props.outer_rect.left + style.padding_x,
        props.outer_rect.top + style.padding_y,
    );

    let available_width = props.outer_rect.width() - props.trailing_button_width;
    let corner = props
        .status
        .filter(|_| !input.is_multiline())
        .and_then(|_| CaptionStatus::for_caption(props.caption, style, available_width));
    let label_width =
        props.outer_rect.width() - style.padding_x * 2.0 - corner.map_or(0.0, |slot| slot.width);
    let label = props.caption.label().map(|label| PositionedParagraph {
        paragraph: build_paragraph(
            fonts,
            label,
            style.label_font_size,
            style.colors.label,
            label_width,
            Run::Adornment,
            style,
        ),
        origin: label_origin,
    });
    let text_top = label_origin.y
        + label
            .as_ref()
            .map_or(0.0, |label| label.paragraph.height() + LABEL_TO_TEXT_GAP);
    let trailing_paragraph = (!props.trailing_text.trim().is_empty()).then(|| {
        build_paragraph(
            fonts,
            props.trailing_text,
            style.text_font_size,
            style.colors.label,
            style.single_line_layout_width,
            Run::Adornment,
            style,
        )
    });
    let trailing_width = trailing_paragraph
        .as_ref()
        .map(|paragraph| sanitized_paragraph_width(paragraph.longest_line()))
        .unwrap_or(0.0);
    let spin_button_width = if props.spin_buttons.is_some() && !input.is_multiline() {
        (style.text_font_size + style.padding_y * 2.0).max(MIN_CONTROL_WIDTH)
    } else {
        0.0
    };

    let spin_section_width = if spin_button_width > 0.0 {
        spin_button_width + SPIN_BUTTON_GAP
    } else {
        0.0
    };

    // A field with an internal caption keeps progress above the editable row.
    // Without a caption, status temporarily replaces the arrow in its slot.
    let inline_status = props.status.is_some() && corner.is_none();
    let suggestion_section_width =
        if !input.is_multiline() && (props.suggestion_button || inline_status) {
            suggestion_slot_width(style, available_width)
        } else {
            0.0
        };

    let text_left_inset = if spin_section_width > 0.0 {
        spin_section_width + style.padding_x
    } else {
        style.padding_x
    };

    let text_right_inset = props.trailing_button_width
        + if suggestion_section_width > 0.0 {
            suggestion_section_width + style.padding_x
        } else if spin_section_width > 0.0 {
            spin_section_width + style.padding_x
        } else if props.trailing_button_width > 0.0 {
            // Inline controls include their own padding. Adding textbox padding
            // as well would leave a second, unnecessary gap before the icon.
            0.0
        } else {
            style.padding_x
        };

    let reserved_trailing_width = if style.reserve_trailing_text_space && trailing_width > 0.0 {
        trailing_width + style.trailing_text_gap
    } else {
        0.0
    };

    let overlay_trailing_width = if !style.reserve_trailing_text_space && trailing_width > 0.0 {
        trailing_width + style.trailing_text_gap
    } else {
        0.0
    };

    let bounds = Rect::from_xywh(
        props.outer_rect.left + text_left_inset,
        text_top,
        (props.outer_rect.width() - text_left_inset - text_right_inset - reserved_trailing_width)
            .max(1.0),
        props.outer_rect.bottom - text_top - style.padding_y,
    );

    let visible_bounds = Rect::from_xywh(
        bounds.left,
        bounds.top,
        (bounds.width() - overlay_trailing_width).max(1.0),
        bounds.height(),
    );

    let trailing_text = trailing_paragraph.map(|paragraph| {
        let origin = Point::new(
            props.outer_rect.right - text_right_inset - trailing_width,
            bounds.top + ((bounds.height() - paragraph.height()) * 0.5).max(0.0),
        );

        PositionedParagraph { paragraph, origin }
    });
    let button_top = bounds.top.round();
    let button_bottom = bounds.bottom.round();
    let button_height = (button_bottom - button_top).max(1.0);
    let spin_buttons = props.spin_buttons.map(|buttons| TextInputSpinButtonLayout {
        // The spinner sections should stay visually locked to the outer
        // textbox edges. The focused border grows from 1 px to 2 px, but
        // that is just a stroke-width change and should not shove the
        // decrement / increment sections inward when focus changes.
        decrement_rect: Rect::from_xywh(
            props.outer_rect.left.round(),
            button_top,
            spin_section_width,
            button_height,
        ),
        increment_rect: Rect::from_xywh(
            (props.outer_rect.right - spin_section_width).round(),
            button_top,
            spin_section_width,
            button_height,
        ),
        increment_enabled: buttons.increment_enabled,
        decrement_enabled: buttons.decrement_enabled,
    });
    let slot = (suggestion_section_width > 0.0).then(|| {
        trailing_slot(
            props.outer_rect.right,
            suggestion_section_width,
            button_top,
            button_top + button_height,
        )
    });
    let suggestion_button = slot.filter(|_| props.suggestion_button && !inline_status);
    let status = props.status.and_then(|mark| {
        corner
            .map(|slot| slot.rect(props.outer_rect))
            .or(slot)
            .map(|rect| (rect, mark))
    });
    // The same sections the text insets reserve: the decrement section on the
    // left, then the caller's button and the suggestion or increment section
    // on the right. Suffix text stays part of the body, as it is not a control.
    let trailing_controls_width = props.trailing_button_width
        + if suggestion_section_width > 0.0 {
            suggestion_section_width
        } else {
            spin_section_width
        };
    let pointer_area = Rect::new(
        props.outer_rect.left + spin_section_width,
        props.outer_rect.top,
        (props.outer_rect.right - trailing_controls_width)
            .max(props.outer_rect.left + spin_section_width),
        props.outer_rect.bottom,
    );
    AdornmentLayout {
        bounds,
        visible_bounds,
        adornments: Adornments {
            label,
            trailing_text,
            spin_buttons,
            suggestion_button,
            status,
            pointer_area,
        },
    }
}

/// The locale secret masks are laid out for, whatever the UI language. The
/// mask's circle (U+25CF) comes from a fallback font, and Chinese, Japanese
/// and Korean fonts draw it as wide as an ideograph, which would make masks
/// in those languages far larger than elsewhere. The English fallback keeps
/// the size the mask was designed with.
const MASK_LOCALE: &str = "en-US";

/// The style of the field's own text. Every other run of the field (the
/// composition, a selection's foreground) derives from it and changes only
/// its color, so a masked value is laid out for `MASK_LOCALE` throughout.
pub(crate) fn base_text_style(
    input: &TextInput,
    style: &TextInputStyle,
    color: Color,
) -> TextStyle {
    let mut text_style = make_text_style(style.text_font_size, color, style);

    if input.is_secret_masked() {
        text_style.set_locale(MASK_LOCALE);
    }

    text_style
}

fn shape_text(
    fonts: &FontContext,
    input: &TextInput,
    style: &TextInputStyle,
    props: TextInputProps<'_>,
    text_bounds: Rect,
) -> (ShapedText, Option<Paragraph>) {
    let display_text = input.display_text();
    let text_color = if style.invalid {
        style.colors.invalid_text
    } else {
        style.colors.text
    };

    let base_text_style = base_text_style(input, style, text_color);
    let inline_preview = (!input.is_multiline() && !input.is_secret())
        .then_some(props.inline_preview)
        .flatten()
        .filter(|preview| !preview.is_empty() && !input.has_active_preedit())
        .map(|preview| {
            build_paragraph(
                fonts,
                preview,
                style.text_font_size,
                style.colors.placeholder,
                style.single_line_layout_width,
                Run::Adornment,
                style,
            )
        });
    let mut paragraph_style = ParagraphStyle::new();
    paragraph_style.set_text_style(&base_text_style);
    paragraph_style.set_text_align(field_alignment(input.is_multiline()));
    let mut builder = horizontal::builder(
        &mut paragraph_style,
        fonts.collection(),
        &display_text,
        input.writing_direction(),
        field_alignment(input.is_multiline()),
    );
    let composition = glyphs::add_runs(
        &mut builder,
        input,
        style,
        props,
        &base_text_style,
        &display_text,
    );

    let mut paragraph = builder.build();
    if input.is_secret_masked() {
        paragraph.use_glyph_order();
    }
    paragraph.layout(if input.is_multiline() {
        text_bounds.width().max(1.0)
    } else {
        style.single_line_layout_width
    });
    (
        ShapedText {
            paragraph,
            display_text,
            preedit_display_range: composition.display,
            preedit_cursor_range: composition.cursor,
        },
        inline_preview,
    )
}

fn position_text(
    input: &mut TextInput,
    style: &TextInputStyle,
    props: TextInputProps<'_>,
    text: &mut ShapedText,
    bounds: Rect,
    visible_bounds: Rect,
) -> TextGeometry {
    let paragraph_width = sanitized_paragraph_width(text.paragraph.longest_line());

    if input.is_multiline() {
        input.set_horizontal_scroll(0.0);
    } else if !props.focused {
        // Single-line fields should read like every other GUI textbox when
        // they are unfocused: start at the beginning of the value instead of
        // preserving whatever caret-following scroll position happened to be
        // active while the field was last edited.
        let scroll = match text.paragraph.direction_at_line(0) {
            TextDirection::LTR => 0.0,
            TextDirection::RTL => (paragraph_width - visible_bounds.width()).max(0.0),
        };
        input.set_horizontal_scroll(scroll);
    } else if let Some(display_caret) = input.display_caret() {
        let caret_rect = caret_rect_for_range(
            &text.paragraph,
            &text.display_text,
            text.preedit_display_range.clone(),
            text.preedit_cursor_range.clone(),
            CaretPosition {
                offset: display_caret,
                affinity: input.caret_affinity(),
            },
            style.line_height(),
            style.caret_width,
        );

        input.set_horizontal_scroll(adjust_single_line_scroll(
            input.horizontal_scroll(),
            caret_rect,
            visible_bounds.width(),
            paragraph_width,
            style.single_line_scroll_padding,
            style.caret_width,
        ));
    } else {
        input.set_horizontal_scroll(0.0);
    }

    let align_single_line_text = !input.is_multiline() && paragraph_width <= bounds.width();

    let origin = Point::new(
        if align_single_line_text {
            aligned_single_line_text_x(
                bounds,
                visible_bounds,
                paragraph_width,
                style.caret_width,
                style.content.alignment(),
                text.paragraph.direction_at_line(0),
            )
        } else {
            bounds.left - input.horizontal_scroll()
        },
        if input.is_secret_masked() && !input.is_multiline() && !text.display_text.is_empty() {
            secret_text_origin_y(&mut text.paragraph, bounds)
        } else {
            bounds.top
        },
    );

    // The password glyphs are optically centered independently of the font's
    // ascent/descent. Give their selection, caret and IME underline one shared
    // centered line box too, rather than shifting the paragraph's asymmetric text boxes
    // along with the glyph origin. Ordinary textboxes retain their original
    // rectangles; this override exists only for single-line secret inputs.
    let secret_line_bounds = (input.is_secret_masked() && !input.is_multiline()).then(|| {
        let height = style.line_height().min(bounds.height().max(0.0));
        Rect::from_xywh(
            bounds.left,
            bounds.center_y() - height * 0.5,
            bounds.width(),
            height,
        )
    });
    let clip = (!input.is_multiline()).then(|| {
        Rect::from_xywh(
            visible_bounds.left,
            props.outer_rect.top,
            visible_bounds.width(),
            props.outer_rect.height(),
        )
    });
    TextGeometry {
        bounds,
        visible_bounds,
        origin,
        secret_line_bounds,
        clip,
    }
}

fn prepare_text_paint(
    fonts: &FontContext,
    input: &TextInput,
    style: &TextInputStyle,
    props: TextInputProps<'_>,
    text: &ShapedText,
    geometry: &TextGeometry,
    inline_preview: Option<Paragraph>,
) -> TextPaint {
    if text.display_text.is_empty() {
        // The shaped body still provides caret and hit-test geometry. A blank
        // field needs no additional paragraph to paint.
        let Some(hint) = props.caption.placeholder() else {
            return TextPaint::Empty;
        };
        let placeholder = build_paragraph(
            fonts,
            hint,
            style.text_font_size,
            style.colors.placeholder,
            if input.is_multiline() {
                geometry.bounds.width()
            } else {
                style.single_line_layout_width
            },
            Run::hint(input),
            style,
        );

        let width = sanitized_paragraph_width(placeholder.longest_line());
        let x = if !input.is_multiline() && width <= geometry.bounds.width() {
            aligned_single_line_text_x(
                geometry.bounds,
                geometry.visible_bounds,
                width,
                0.0,
                style.content.alignment(),
                placeholder.direction_at_line(0),
            )
        } else {
            geometry.bounds.left
        };

        TextPaint::Placeholder(PositionedParagraph {
            paragraph: placeholder,
            origin: Point::new(x, geometry.bounds.top),
        })
    } else {
        let inline_preview = inline_preview.and_then(|paragraph| {
            let caret_rect = caret_rect(
                &text.paragraph,
                &text.display_text,
                CaretPosition::downstream(text.display_text.len()),
                style.line_height(),
                style.caret_width,
            );

            let origin = Point::new(
                (geometry.origin.x + caret_rect.left).max(geometry.visible_bounds.left),
                geometry.origin.y,
            );

            // The completion preview should look like a continuation of the
            // already typed text, so it is anchored to the current insertion
            // point instead of being rendered as a separate overlay widget.
            (origin.x < geometry.visible_bounds.right)
                .then_some(PositionedParagraph { paragraph, origin })
        });
        TextPaint::Text { inline_preview }
    }
}

fn prepare_caret(
    input: &TextInput,
    style: &TextInputStyle,
    text: &ShapedText,
    geometry: &TextGeometry,
) -> Option<PreparedCaret> {
    input.display_caret().map(|display_caret| {
        let caret_rect = caret_rect_for_range(
            &text.paragraph,
            &text.display_text,
            text.preedit_display_range.clone(),
            text.preedit_cursor_range.clone(),
            CaretPosition {
                offset: display_caret,
                affinity: input.caret_affinity(),
            },
            style.line_height(),
            style.caret_width,
        );

        let caret_rect = snap_caret_rect_horizontally(align_secret_editing_rect(
            offset_rect(caret_rect, geometry.origin.x, geometry.origin.y),
            geometry.secret_line_bounds,
        ));
        PreparedCaret {
            rect: caret_rect,
            hint: input.ime_hint(),
        }
    })
}
