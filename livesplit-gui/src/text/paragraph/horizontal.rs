//! Character movement and range collapse for the portable text controls. AppKit
//! navigates its own text views. Layout supplies wrap positions in the source text.

use crate::{
    graphics::text::{Affinity, FontCollection, ParagraphStyle, TextAlign, TextDirection},
    text::{
        boundaries::{next_grapheme_boundary, previous_grapheme_boundary, utf16_to_utf8},
        editor::Movement,
        paragraph::{
            CaretPosition, HARD_BREAKS, Paragraph, ParagraphBuilder, chromium, inline_text, line_at,
        },
    },
};
use std::ops::Range;
use unicode_bidi::{BidiClass, Direction, bidi_class, get_base_direction};

/// Unicode paragraph direction, with LTR as the fallback for neutral text.
pub(crate) fn paragraph_direction(text: &str) -> TextDirection {
    if get_base_direction(text) == Direction::Rtl {
        TextDirection::RTL
    } else {
        TextDirection::LTR
    }
}

/// Apply the field's reading order while retaining its caller's alignment.
pub(crate) fn builder(
    style: &mut ParagraphStyle,
    fonts: FontCollection,
    text: &str,
    direction: Option<TextDirection>,
    align: TextAlign,
) -> ParagraphBuilder {
    if !inline_text::needs_projection(text)
        && let Some(base) = direction.or_else(|| text.is_ascii().then_some(TextDirection::LTR))
    {
        style.set_text_direction(base);
        ParagraphBuilder::uniform(style, fonts, base)
    } else {
        ParagraphBuilder::directed(style, fonts, text, direction, align)
    }
}

/// A shaped snapshot is optional because the user can edit again before the
/// next frame. Character navigation always operates on the current text.
#[derive(Clone, Copy)]
pub(crate) struct Body<'a> {
    pub(crate) text: &'a str,
    pub(crate) layout: Option<&'a Paragraph>,
    pub(crate) direction: Option<TextDirection>,
}

impl Body<'_> {
    /// Blink treats a textarea as one enclosing block, even when each hard
    /// line shapes in a different direction. A Markdown paragraph is its own
    /// block. HTML dir=auto takes the first strong character anywhere in the
    /// value, including after a newline or inside a directional isolate.
    pub(crate) fn block_direction(self) -> TextDirection {
        self.direction
            .unwrap_or_else(|| automatic_direction(self.text.chars()))
    }

    pub(crate) fn arrow_direction(self, offset: usize, extend: bool) -> TextDirection {
        if extend {
            self.block_direction()
        } else {
            self.direction
                .unwrap_or_else(|| paragraph_direction(&self.text[paragraph_at(self.text, offset)]))
        }
    }
}

/// HTML dir=auto takes the first strong character across inline formatting.
/// Neutral prefixes (including an inline image) do not pick a reading order.
pub(crate) fn automatic_direction(mut chars: impl Iterator<Item = char>) -> TextDirection {
    chars
        .find_map(|c| match bidi_class(c) {
            BidiClass::L => Some(TextDirection::LTR),
            BidiClass::R | BidiClass::AL => Some(TextDirection::RTL),
            _ => None,
        })
        .unwrap_or(TextDirection::LTR)
}

/// A plain step and the first Shift step both start from an empty selection.
/// The gesture must survive dispatch because Blink uses different directions.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ArrowAction {
    Move,
    Extend,
    Collapse(usize),
}

impl ArrowAction {
    pub(crate) fn new(extend: bool, anchor: Option<usize>) -> Self {
        if extend {
            Self::Extend
        } else {
            anchor.map_or(Self::Move, Self::Collapse)
        }
    }

    pub(crate) fn collapse_anchor(self) -> Option<usize> {
        match self {
            Self::Collapse(anchor) => Some(anchor),
            Self::Move | Self::Extend => None,
        }
    }
}

pub(crate) fn paragraph_at(text: &str, offset: usize) -> Range<usize> {
    let start = text[..offset]
        .rmatch_indices(HARD_BREAKS)
        .next()
        .map_or(0, |(at, c)| at + c.len());
    let end = text[offset..]
        .find(HARD_BREAKS)
        .map_or(text.len(), |at| offset + at);
    start..end
}

/// A physical arrow maps to a logical direction for Chromium character
/// steps and word commands.
pub(crate) fn backwards(movement: Movement, direction: TextDirection) -> bool {
    match movement {
        Movement::Left | Movement::WordLeft => direction == TextDirection::LTR,
        Movement::Right | Movement::WordRight => direction == TextDirection::RTL,
        _ => unreachable!("only horizontal commands have a horizontal direction"),
    }
}

/// Collapse a range or step a grapheme in the direction already resolved by the caller.
pub(crate) fn logical_character(
    text: &str,
    caret: usize,
    anchor: Option<usize>,
    backward: bool,
) -> usize {
    if let Some(anchor) = anchor {
        if backward {
            anchor.min(caret)
        } else {
            anchor.max(caret)
        }
    } else if backward {
        previous_grapheme_boundary(text, caret)
    } else {
        next_grapheme_boundary(text, caret)
    }
}

fn visual_line(
    text: &str,
    layout: Option<&Paragraph>,
    caret: CaretPosition,
    hard: &Range<usize>,
) -> Range<usize> {
    layout
        .and_then(|layout| layout.get_line_metrics_at(line_at(layout, text, caret)?))
        .map(|m| {
            utf16_to_utf8(text, m.start_index).max(hard.start)
                ..utf16_to_utf8(text, m.end_index).min(hard.end)
        })
        .filter(|range| {
            range.contains(&caret.offset)
                || (range.start <= caret.offset && range.end == caret.offset)
        })
        .unwrap_or_else(|| hard.clone())
}

/// VisibleStart uses downstream affinity; VisibleEnd uses upstream affinity.
/// This matters at a soft wrap. Different document blocks can each supply
/// a different paragraph direction.
fn endpoint(body: Body<'_>, caret: CaretPosition) -> TextDirection {
    let hard = paragraph_at(body.text, caret.offset);
    let base = body
        .direction
        .unwrap_or_else(|| paragraph_direction(&body.text[hard.clone()]));
    if hard.is_empty() || (base == TextDirection::LTR && body.text[hard.clone()].is_ascii()) {
        return base;
    }
    let line = visual_line(body.text, body.layout, caret, &hard);
    if line.is_empty() {
        return base;
    }
    chromium::Line::new(body.text, hard, line, base, body.direction.is_none())
        .direction_at(caret.offset)
}

/// SelectionModifier::DirectionOf returns the common inline direction of
/// both endpoints, or the focused block's base if they disagree.
pub(crate) fn selection_direction(
    start: (Body<'_>, usize),
    end: (Body<'_>, usize),
    base: TextDirection,
) -> TextDirection {
    let a = endpoint(start.0, CaretPosition::downstream(start.1));
    if a == base {
        return base;
    }
    let b = endpoint(
        end.0,
        CaretPosition {
            offset: end.1,
            affinity: Affinity::Upstream,
        },
    );
    if a == b { a } else { base }
}

/// A collapsed caret follows its hard line, while a range can span multiple
/// inline directions. Across document blocks the caller orders the endpoints.
pub(crate) fn character(
    body: Body<'_>,
    caret: usize,
    action: ArrowAction,
    movement: Movement,
) -> usize {
    // SelectionModifier::ModifyMovingRight/Left reads the focused line
    // for a caret, or the inline endpoints for a range. In contrast,
    // ModifyExtendingRight/LeftInternal uses the enclosing block. Using
    // the line for Shift makes selection reverse at an opposite-direction LF.
    // https://chromium.googlesource.com/chromium/src/+/158.0.8127.88/third_party/blink/renderer/core/editing/selection_modifier.cc
    let direction = match action {
        ArrowAction::Collapse(anchor) => selection_direction(
            (body, anchor.min(caret)),
            (body, anchor.max(caret)),
            body.block_direction(),
        ),
        ArrowAction::Move | ArrowAction::Extend => {
            body.arrow_direction(caret, action == ArrowAction::Extend)
        }
    };
    logical_character(
        body.text,
        caret,
        action.collapse_anchor(),
        backwards(movement, direction),
    )
}

#[cfg(test)]
mod tests {
    use crate::{
        graphics::text::TextDirection,
        text::{
            editor::Movement,
            paragraph::horizontal::{ArrowAction, Body, character, selection_direction},
        },
    };

    #[track_caller]
    fn step(
        text: &str,
        focus: usize,
        anchor: Option<usize>,
        movement: Movement,
        direction: Option<TextDirection>,
    ) -> usize {
        let byte = |character| {
            text.char_indices()
                .map(|(i, _)| i)
                .chain([text.len()])
                .nth(character)
                .unwrap()
        };
        let next = character(
            Body {
                text,
                direction,
                layout: None,
            },
            byte(focus),
            ArrowAction::new(false, anchor.map(byte)),
            movement,
        );
        text[..next].chars().count()
    }

    #[test]
    fn chromium_steps_in_paragraph_order_but_collapses_in_selection_direction() {
        for (text, direction, right, right_edge) in [
            ("abc אבגד def", TextDirection::LTR, 7, 5),
            ("abc مرحبا def", TextDirection::LTR, 7, 5),
            ("אבג abcde דהו", TextDirection::RTL, 5, 7),
            ("אבג 12345 דהו", TextDirection::RTL, 5, 7),
        ] {
            for (key, step_to, collapse_to) in [
                (Movement::Right, right, right_edge),
                (Movement::Left, 12 - right, 12 - right_edge),
            ] {
                assert_eq!(step(text, 6, None, key, Some(direction)), step_to);
                for (focus, anchor) in [(5, 7), (7, 5)] {
                    assert_eq!(
                        step(text, focus, Some(anchor), key, Some(direction)),
                        collapse_to
                    );
                }
            }
        }
        // Opposite endpoint directions fall back to the focused paragraph.
        assert_eq!(step("abc אבגד def", 6, Some(1), Movement::Right, None), 6);
    }

    #[test]
    fn chromium_shift_arrows_cross_opposing_lines_in_the_fields_reading_order() {
        // Physical Shift+Right and Shift+Left in an automatic Linux Chrome
        // textarea keep their direction even if the first strong letter is on
        // a later line, inside an isolate, or opposite to an explicit override.
        for (text, direction, forward) in [
            (
                "Left to right.\nשלום עולם\n🎨e\u{301}",
                None,
                Movement::Right,
            ),
            ("אב\ncd\nהו", None, Movement::Left),
            ("12\nאב\ncd", None, Movement::Left),
            ("\u{2067}אב\u{2069}abc\nדה", None, Movement::Left),
            ("אב\ncd", Some(TextDirection::LTR), Movement::Right),
            ("ab\nגד", Some(TextDirection::RTL), Movement::Left),
        ] {
            let body = Body {
                text,
                layout: None,
                direction,
            };
            let backward = if forward == Movement::Right {
                Movement::Left
            } else {
                Movement::Right
            };
            let offsets: Vec<_> = crate::text::boundaries::grapheme_boundaries(text).collect();

            let mut caret = 0;
            for (key, from, to) in [(forward, 0, text.len()), (backward, text.len(), 0)] {
                assert_eq!(caret, from);
                for i in 1..offsets.len() {
                    caret = character(body, caret, ArrowAction::Extend, key);
                    let expected = offsets[if from == 0 { i } else { offsets.len() - 1 - i }];
                    assert_eq!(caret, expected, "{text:?} {key:?}");
                }
                assert_eq!(caret, to);
            }
        }
    }

    #[test]
    fn chromium_multiline_moves_extensions_and_collapses_choose_distinct_directions() {
        let text = "אב\nabc אבג\nדה";
        let body = Body {
            text,
            layout: None,
            direction: None,
        };
        let line = text.find("abc").unwrap();
        let caret = line + 1;
        let right = |action| character(body, caret, action, Movement::Right);

        assert_eq!(right(ArrowAction::Move), line + 2);
        assert_eq!(right(ArrowAction::Extend), line);
        // Different endpoint directions fall back to the RTL field even
        // though the focus is on its LTR line. Two Latin ends stay LTR.
        assert_eq!(right(ArrowAction::Collapse(0)), 0);
        assert_eq!(right(ArrowAction::Collapse(line)), line + 1);
    }

    #[test]
    fn collapsing_at_shared_fragment_offsets_matches_blink_including_nested_digits() {
        // Each row starts at the next logical offset. For every possible
        // non-empty range ending after it, '<' means Right chose the start.
        // Generated with physical ArrowRight in Chrome for Testing on Linux;
        // the embedding cases also occur in Blink's select-bidi-run.html.
        for (text, base, expected) in [
            (
                "a אבג b",
                TextDirection::LTR,
                &[">>>>>>>", ">>>>>>", ">>>>>", "<<>>", "<>>", ">>", ">"][..],
            ),
            (
                "א abc ב",
                TextDirection::RTL,
                &["<<<<<<<", "<<<<<<", ">><<<", "><<<", "<<<", "<<", "<"],
            ),
            (
                "aקל12יםd",
                TextDirection::LTR,
                &[
                    ">>>>>>>>", ">>>>>>>", ">>><<>", ">>>>>", ">>>>", ">>>", "<>", ">",
                ],
            ),
        ] {
            let body = Body {
                text,
                direction: Some(base),
                layout: None,
            };
            let offsets: Vec<_> = text
                .char_indices()
                .map(|(i, _)| i)
                .chain([text.len()])
                .collect();
            for (i, row) in expected.iter().enumerate() {
                let actual: String = offsets[i + 1..]
                    .iter()
                    .map(|&end| {
                        if selection_direction((body, offsets[i]), (body, end), base)
                            == TextDirection::RTL
                        {
                            '<'
                        } else {
                            '>'
                        }
                    })
                    .collect();
                assert_eq!(&actual, row, "{text:?} at {i}");
            }
        }
    }

    #[test]
    fn chromium_collapses_across_invisible_formatting_at_the_rendered_fragment() {
        // Formatting marks remain addressable even though their advance
        // is zero. A form feed belongs to neither neighboring text fragment.
        for (text, base, a, b) in [
            ("\u{2067}אב\u{2069}abc", None, 4, 6),
            ("a\u{202b}אב\u{202c}def", Some(TextDirection::RTL), 0, 1),
            ("x\u{c}אב", Some(TextDirection::RTL), 1, 0),
        ] {
            for (focus, anchor) in [(a, b), (b, a)] {
                assert_eq!(step(text, focus, Some(anchor), Movement::Right, base), a);
                assert_eq!(step(text, focus, Some(anchor), Movement::Left, base), b);
            }
        }
    }

    #[test]
    fn word_arrows_follow_the_paragraph_even_inside_an_opposing_run() {
        for base in [TextDirection::LTR, TextDirection::RTL] {
            assert_eq!(
                super::backwards(Movement::WordRight, base),
                base == TextDirection::RTL
            );
            assert_eq!(
                super::backwards(Movement::WordLeft, base),
                base == TextDirection::LTR
            );
        }
    }
}
