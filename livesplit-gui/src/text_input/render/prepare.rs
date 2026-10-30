//! One text-input frame's shaping, scroll adjustment and explicit geometry.
//!
//! Preparation owns no canvas or native effects. It moves the existing display
//! buffer and paragraphs into one frame without cloning them or adding shaping
//! passes. Label paragraphs live through preparation instead of being dropped
//! immediately after painting; all temporary adornments are released this frame.
//! Callers paint and retain the resulting paragraph against the same input/style.

use crate::{
    FontContext, ImeCursorArea,
    text_input::{
        SelectionAppearance, TextInput, TextInputProps, TextInputStyle,
        geometry::{
            LABEL_TO_TEXT_GAP, align_secret_editing_rect, aligned_single_line_text_x,
            caret_rect_for_display, caret_rect_for_range, offset_rect, sanitized_paragraph_width,
            secret_text_origin_y, snap_caret_rect_horizontally,
        },
        layout::TextInputSpinButtonLayout,
        paragraph::{build_paragraph, make_preedit_style, make_text_style},
        text::adjust_single_line_scroll,
    },
};
use skia_safe::{
    Point, Rect,
    textlayout::{Paragraph, ParagraphBuilder, ParagraphStyle},
};
use std::ops::Range;

// Logical-pixel gaps and minimum control width preserve the text/control spacing
// when small fonts would otherwise make the spinner or suggestion target tiny.
const SPIN_BUTTON_GAP: f32 = 6.0;
const SUGGESTION_BUTTON_GAP: f32 = 6.0;
const MIN_CONTROL_WIDTH: f32 = 16.0;

pub(crate) struct PositionedParagraph {
    pub(crate) paragraph: Paragraph,
    pub(crate) origin: Point,
}

pub(crate) struct ShapedText {
    pub(crate) paragraph: Paragraph,
    pub(crate) display_text: String,
    pub(crate) selection: Range<usize>,
    pub(crate) active_preedit_range: Option<Range<usize>>,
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
}

pub(crate) enum TextPaint {
    Text {
        inline_preview: Option<PositionedParagraph>,
    },
    Placeholder(PositionedParagraph),
}

pub(crate) struct PreparedCaret {
    pub(crate) area: ImeCursorArea,
    pub(crate) visible_rect: Option<Rect>,
}

pub(crate) struct PreparedTextInput {
    pub(crate) text: ShapedText,
    pub(crate) geometry: TextGeometry,
    pub(crate) adornments: Adornments,
    pub(crate) paint: TextPaint,
    pub(crate) caret: Option<PreparedCaret>,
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
    let caret = prepare_caret(input, style, props, &text, &geometry);
    PreparedTextInput {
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
    let has_label = !props.label.trim().is_empty();

    let label_origin = Point::new(
        props.outer_rect.left + style.padding_x,
        props.outer_rect.top + style.padding_y,
    );

    let label = has_label.then(|| PositionedParagraph {
        paragraph: build_paragraph(
            fonts,
            props.label,
            style.label_font_size,
            style.colors.label,
            props.outer_rect.width() - style.padding_x * 2.0,
            false,
            style,
        ),
        origin: label_origin,
    });
    let label_height = label.as_ref().map_or(0.0, |label| label.paragraph.height());
    let text_top = label_origin.y + label_height + if has_label { LABEL_TO_TEXT_GAP } else { 0.0 };
    let trailing_paragraph = (!props.trailing_text.trim().is_empty()).then(|| {
        build_paragraph(
            fonts,
            props.trailing_text,
            style.text_font_size,
            style.colors.label,
            style.single_line_layout_width,
            false,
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

    let suggestion_button_width = if props.suggestion_button && !input.is_multiline() {
        (style.text_font_size + style.padding_y * 2.0).max(MIN_CONTROL_WIDTH)
    } else {
        0.0
    };

    let suggestion_section_width = if suggestion_button_width > 0.0 {
        suggestion_button_width + SUGGESTION_BUTTON_GAP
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
    let suggestion_button = props.suggestion_button.then(|| {
        Rect::from_xywh(
            (props.outer_rect.right - suggestion_section_width).round(),
            button_top,
            suggestion_section_width,
            button_height,
        )
    });
    AdornmentLayout {
        bounds,
        visible_bounds,
        adornments: Adornments {
            label,
            trailing_text,
            spin_buttons,
            suggestion_button,
        },
    }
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

    let base_text_style = make_text_style(style.text_font_size, text_color, style);
    let preedit_style = make_preedit_style(style);
    let inline_preview = (!input.is_multiline() && !input.is_secret())
        .then_some(props.inline_preview)
        .flatten()
        .filter(|preview| !preview.is_empty() && input.preedit().is_none())
        .map(|preview| {
            build_paragraph(
                fonts,
                preview,
                style.text_font_size,
                style.colors.placeholder,
                style.single_line_layout_width,
                false,
                style,
            )
        });
    let mut paragraph_style = ParagraphStyle::new();
    paragraph_style.set_text_style(&base_text_style);
    let mut builder = ParagraphBuilder::new(&paragraph_style, fonts.collection());
    let selection = input.selection_range();
    let preedit_display_range = input.preedit().map(|preedit| {
        selection.start..(selection.start + preedit.text.len()).min(display_text.len())
    });
    let preedit_cursor_range = input.preedit().and_then(|preedit| {
        preedit.cursor.map(|(begin, end)| {
            let begin = (selection.start + begin).min(display_text.len());
            let end = (selection.start + end).min(display_text.len());
            begin..end
        })
    });
    let active_preedit_range = preedit_cursor_range
        .as_ref()
        .filter(|range| !range.is_empty())
        .cloned();

    if let Some(preedit) = input.preedit() {
        builder.push_style(&base_text_style);

        builder.add_text(
            input
                .presentation_text(&input.text()[..selection.start])
                .as_ref(),
        );

        builder.pop();
        builder.push_style(&preedit_style);
        builder.add_text(input.presentation_text(&preedit.text).as_ref());
        builder.pop();
        builder.push_style(&base_text_style);

        builder.add_text(
            input
                .presentation_text(&input.text()[selection.end..])
                .as_ref(),
        );

        builder.pop();
    } else if let Some(selected_color) = style
        .colors
        .selected_text
        .filter(|_| props.selection != SelectionAppearance::Hidden && input.has_selection())
    {
        // Shape the selection as another run in the same paragraph. This keeps
        // glyph metrics, hit testing and bidi order identical and adds no second
        // paragraph or per-frame readback. Presentation hides secret text just
        // as it does for the ordinary and IME paths.
        builder.push_style(&base_text_style);

        builder.add_text(
            input
                .presentation_text(&display_text[..selection.start])
                .as_ref(),
        );

        builder.pop();
        let selected_style = make_text_style(style.text_font_size, selected_color, style);
        builder.push_style(&selected_style);

        builder.add_text(
            input
                .presentation_text(&display_text[selection.clone()])
                .as_ref(),
        );

        builder.pop();
        builder.push_style(&base_text_style);

        builder.add_text(
            input
                .presentation_text(&display_text[selection.end..])
                .as_ref(),
        );

        builder.pop();
    } else {
        builder.push_style(&base_text_style);
        builder.add_text(input.presentation_text(&display_text).as_ref());
        builder.pop();
    }

    let mut paragraph = builder.build();
    paragraph.layout(if input.is_multiline() {
        text_bounds.width().max(1.0)
    } else {
        style.single_line_layout_width
    });
    (
        ShapedText {
            paragraph,
            display_text,
            selection,
            active_preedit_range,
            preedit_display_range,
            preedit_cursor_range,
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
        input.set_horizontal_scroll(0.0);
    } else if let Some(display_caret) = input.display_caret() {
        let caret_rect = caret_rect_for_range(
            &text.paragraph,
            &text.display_text,
            text.preedit_display_range.clone(),
            text.preedit_cursor_range.clone(),
            display_caret,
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
                style.single_line_text_align,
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
    // centered line box too, rather than shifting Skia's asymmetric text boxes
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
        let placeholder = build_paragraph(
            fonts,
            props.placeholder,
            style.text_font_size,
            style.colors.placeholder,
            if input.is_multiline() {
                geometry.bounds.width()
            } else {
                style.single_line_layout_width
            },
            true,
            style,
        );

        let width = sanitized_paragraph_width(placeholder.longest_line());
        let x = if !input.is_multiline() && width <= geometry.bounds.width() {
            aligned_single_line_text_x(
                geometry.bounds,
                geometry.visible_bounds,
                width,
                0.0,
                style.single_line_text_align,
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
            let caret_rect = caret_rect_for_display(
                &text.paragraph,
                &text.display_text,
                text.display_text.len(),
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
    props: TextInputProps<'_>,
    text: &ShapedText,
    geometry: &TextGeometry,
) -> Option<PreparedCaret> {
    input.display_caret().map(|display_caret| {
        let has_active_preedit_range = text
            .active_preedit_range
            .as_ref()
            .is_some_and(|range| !range.is_empty());
        let should_draw_caret = props.focused
            && (!input.has_selection() || input.preedit().is_some())
            && !has_active_preedit_range
            && (input.preedit().and_then(|preedit| preedit.cursor).is_some()
                || props.caret_visible);

        let caret_rect = caret_rect_for_range(
            &text.paragraph,
            &text.display_text,
            text.preedit_display_range.clone(),
            text.preedit_cursor_range.clone(),
            display_caret,
            style.line_height(),
            style.caret_width,
        );

        let caret_rect = snap_caret_rect_horizontally(align_secret_editing_rect(
            offset_rect(caret_rect, geometry.origin.x, geometry.origin.y),
            geometry.secret_line_bounds,
        ));
        PreparedCaret {
            visible_rect: should_draw_caret.then_some(caret_rect),
            area: ImeCursorArea {
                position: Point::new(caret_rect.left, caret_rect.top),
                hint: input.ime_hint(),
                size: (
                    caret_rect.width().ceil().max(1.0),
                    caret_rect.height().ceil().max(1.0),
                ),
            },
        }
    })
}
