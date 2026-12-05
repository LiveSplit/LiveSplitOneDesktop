//! Caret and pointer positions at the edges of bidirectional runs. Blink can interpret
//! one physical edge as two logical offsets. Resolve those offsets from the
//! shaped line; the selection gesture decides which applies while dragging.
//! The corresponding Blink code is RangeSelectionAdjuster and the stored
//! original anchor in SelectionController::SetNonDirectionalSelectionIfNeeded.
//! <https://chromium.googlesource.com/chromium/src/+/158.0.8127.88/third_party/blink/web_tests/editing/selection/select-bidi-run.html>

use crate::{
    graphics::text::{Affinity, TextDirection},
    text::{
        boundaries::utf16_to_utf8,
        paragraph::{
            CaretPosition, LineEdge, Paragraph,
            chromium::{Edge, Line},
            horizontal::paragraph_at,
            line_at,
        },
        selection::RunBoundary,
    },
};
use std::{
    cell::{OnceCell, RefCell},
    ops::Range,
};
use unicode_bidi::Level;

#[derive(Clone, Copy)]
pub(crate) struct Boundary {
    pub(crate) outer: CaretPosition,
    inner: CaretPosition,
    start: usize,
    end: usize,
    level: Level,
    left: bool,
}

impl Boundary {
    pub(crate) fn in_positions<P>(self, position: impl Fn(usize) -> P) -> RunBoundary<P> {
        RunBoundary {
            inner: position(self.inner.offset),
            start: position(self.start),
            end: position(self.end),
            level: self.level.number(),
            left: self.left,
            affinity: self.inner.affinity,
        }
    }
}

/// Owned by the shaped paragraph and invalidated on reflow. Painting a caret
/// and interpreting a pointer hit use different Blink adjustments over the
/// same visual runs. Retain the last line; build its drag targets on demand.
#[derive(Default)]
pub(crate) struct Boundaries {
    plain: OnceCell<bool>,
    line: RefCell<Option<(usize, Edges)>>,
}

impl Boundaries {
    pub(crate) fn reflow(&mut self) {
        *self.line.get_mut() = None;
    }

    pub(crate) fn use_glyph_order(&mut self) {
        self.plain = OnceCell::from(true);
        self.reflow();
    }

    fn with_line<T>(
        &self,
        paragraph: &Paragraph,
        text: &str,
        caret: CaretPosition,
        f: impl FnOnce(&Edges) -> Option<T>,
    ) -> Option<T> {
        if *self
            .plain
            .get_or_init(|| text.is_ascii() && paragraph.direction_at_line(0) == TextDirection::LTR)
        {
            return None;
        }
        let line = line_at(paragraph, text, caret)?;
        let mut cached = self.line.borrow_mut();
        if cached
            .as_ref()
            .is_none_or(|(previous, _)| *previous != line)
        {
            let metrics = paragraph.get_line_metrics_at(line)?;
            let hard = paragraph_at(text, caret.offset);
            let start = utf16_to_utf8(text, metrics.start_index).clamp(hard.start, hard.end);
            let end = utf16_to_utf8(text, metrics.end_index).clamp(start, hard.end);
            *cached = Some((
                line,
                Edges::new(
                    text,
                    hard,
                    start..end,
                    paragraph.direction_at_line(line),
                    paragraph.automatic(),
                ),
            ));
        }
        f(&cached.as_ref()?.1)
    }

    pub(crate) fn get(
        &self,
        paragraph: &Paragraph,
        text: &str,
        caret: CaretPosition,
    ) -> Option<Boundary> {
        self.with_line(paragraph, text, caret, |edges| edges.at(caret))
    }

    /// Resolve a stored offset to the glyph edge Blink would paint. The
    /// returned offset identifies a glyph only; editing and accessibility
    /// selections continue to use the original logical offset.
    pub(crate) fn rendered_glyph(
        &self,
        paragraph: &Paragraph,
        text: &str,
        caret: CaretPosition,
    ) -> Option<CaretPosition> {
        self.with_line(paragraph, text, caret, |edges| {
            Some(edges.line.position(edges.line.rendered_edge(caret.offset)?))
        })
    }

    pub(crate) fn line_edge(
        &self,
        paragraph: &Paragraph,
        text: &str,
        start: CaretPosition,
        edge: LineEdge,
    ) -> Option<CaretPosition> {
        self.with_line(paragraph, text, start, |edges| edges.line.line_edge(edge))
    }

    pub(crate) fn existing_anchor<P>(
        &self,
        paragraph: &Paragraph,
        text: &str,
        caret: CaretPosition,
        position: impl Fn(usize) -> P,
    ) -> Option<RunBoundary<P>> {
        self.with_line(paragraph, text, caret, |edges| {
            let line = &edges.line;
            let edge = line.rendered_edge(caret.offset)?;
            Some(edges.at(line.position(edge))?.in_positions(position))
        })
    }
}

/// Positive-width glyphs on either side of a visual edge can return different
/// raw hits. Index both by offset and affinity, so either half-glyph produces
/// the same boundary. Never join visual neighbors across a soft wrap.
struct Edges {
    entries: OnceCell<Vec<(CaretPosition, Boundary)>>,
    logical: Range<usize>,
    line: Line,
}

fn key(caret: CaretPosition) -> (usize, bool) {
    (caret.offset, caret.affinity == Affinity::Downstream)
}

impl Edges {
    fn at(&self, caret: CaretPosition) -> Option<Boundary> {
        let entries = self.entries.get_or_init(|| self.pointer_entries());
        entries
            .binary_search_by_key(&key(caret), |(raw, _)| key(*raw))
            .ok()
            .map(|i| entries[i].1)
    }

    fn new(
        text: &str,
        hard: Range<usize>,
        line: Range<usize>,
        base: TextDirection,
        automatic: bool,
    ) -> Self {
        Self {
            line: Line::new(text, hard, line.clone(), base, automatic),
            logical: line,
            entries: OnceCell::new(),
        }
    }

    fn pointer_entries(&self) -> Vec<(CaretPosition, Boundary)> {
        let line = &self.line;
        let mut entries = Vec::new();
        if line.runs.is_empty() {
            return entries;
        }
        for split in 0..=line.runs.len() {
            let prior = split.checked_sub(1);
            let next = (split < line.runs.len()).then_some(split);
            if let (Some(a), Some(b)) = (prior, next)
                && line.runs[a].level == line.runs[b].level
            {
                continue;
            }
            let left = match (prior, next) {
                (Some(a), Some(b)) => line.runs[b].level > line.runs[a].level,
                _ => prior.is_none(),
            };
            let i = (if left { next } else { prior })
                .expect("a nonempty line has a run on at least one side");
            let inner = line.position(Edge { run: i, left });
            let level = line.runs[i].level;
            let last = line.last(i, !left, |l| l >= level);
            let group = &line.runs[i.min(last)..=i.max(last)];
            let range = group.iter().fold(line.runs[i].bytes.clone(), |r, run| {
                r.start.min(run.bytes.start)..r.end.max(run.bytes.end)
            });

            // Store a lookup for each raw glyph edge. The two sides can
            // produce distinct ordinary hits inside nested digit runs.
            for edge in [
                prior.map(|run| Edge { run, left: false }),
                next.map(|run| Edge { run, left: true }),
            ]
            .into_iter()
            .flatten()
            {
                let raw = line.position(edge);
                let mut outer = line.position(line.hit(edge));
                // Blink returns a logical position, then resolves it back to a
                // physical caret for paint. Our renderers use affinity for
                // that second step. Keep the glyph edge actually hit when
                // possible, including the virtual paragraph edge after a
                // trailing Hebrew run in an English paragraph.
                if outer.offset == raw.offset {
                    outer = raw;
                } else if let Some(neighbor) = line.adjacent(edge.run, edge.left) {
                    let adjacent = line.position(Edge {
                        run: neighbor,
                        left: !edge.left,
                    });
                    if outer.offset == adjacent.offset {
                        outer = adjacent;
                    }
                } else if outer.offset == self.logical.start {
                    outer.affinity = Affinity::Upstream;
                } else if outer.offset == self.logical.end {
                    outer.affinity = Affinity::Downstream;
                }
                entries.push((
                    raw,
                    Boundary {
                        outer,
                        inner,
                        level,
                        left,
                        start: range.start,
                        end: range.end,
                    },
                ));
            }
        }
        entries.sort_unstable_by_key(|(raw, _)| key(*raw));
        entries
    }
}

#[cfg(all(test, not(native_text)))]
mod tests {
    use crate::{
        FontContext,
        graphics::{
            Point,
            text::{FontMgr, ParagraphStyle, TextAlign, TextDirection, TextStyle},
        },
        text::{
            editor::TextInputField,
            paragraph::{
                CaretPosition, Paragraph, ParagraphBuilder, caret_rect, pointer::Boundaries,
            },
            selection::{Anchor, ClickCount, Hit},
        },
    };

    #[track_caller]
    fn shape(text: &str, base: TextDirection) -> Paragraph {
        let fonts = FontContext::new(FontMgr::new());
        let mut run = TextStyle::new();
        run.set_font_size(20.0);
        let mut style = ParagraphStyle::new();
        style.set_text_style(&run);
        style.set_text_align(TextAlign::Left);
        style.set_text_direction(base);
        let mut builder = ParagraphBuilder::uniform(&style, fonts.collection(), base);
        builder.add_text(text);
        let mut paragraph = builder.build();
        paragraph.layout(500.0);
        paragraph
    }

    // Sample every logical pixel, just as in the Chromium Linux fixture.
    // Comparing changes of range makes this independent of fonts, glyph
    // widths, pointer-event coalescing, and the distance between letters.
    #[track_caller]
    fn sweep(text: &str, base: TextDirection, reverse: bool) -> Vec<(usize, usize)> {
        let paragraph = shape(text, base);
        let width = paragraph.longest_line().round() as i32;
        let boundaries = Boundaries::default();
        let hit = |x: i32| {
            Hit::in_paragraph(
                &paragraph,
                text,
                Point::new(x as f32, paragraph.height() / 2.0),
                false,
                Some(&boundaries),
                |offset| offset,
            )
        };
        let mut field = TextInputField::new((), text.into(), false);
        let x = |n: i32| if reverse { n } else { width - n };
        let (gesture, click) = ClickCount::Single.begin(hit(x(2)), None, &mut field.input);
        let chars = |byte: usize| text[..byte].chars().count();
        let mut trace = vec![(chars(click.anchor), chars(click.focus))];
        let mut anchor = click.anchor;
        for n in 2..=width + 4 {
            let selection = gesture.extend(anchor, hit(x(n)), &mut field.input);
            anchor = selection.anchor;
            let range = (chars(anchor), chars(selection.focus));
            if trace.last() != Some(&range) {
                trace.push(range);
            }
        }
        trace
    }

    #[test]
    fn clicking_and_resuming_a_drag_at_the_outer_edge_of_a_hebrew_run() {
        let text = "abcאבג";
        let paragraph = shape(text, TextDirection::LTR);
        let right = paragraph.longest_line();
        let boundaries = Boundaries::default();
        let hit = |x| {
            Hit::in_paragraph(
                &paragraph,
                text,
                Point::new(x, paragraph.height() / 2.0),
                false,
                Some(&boundaries),
                |offset| offset,
            )
        };
        let press = hit(right - 1.0);
        let caret = CaretPosition {
            offset: press.caret,
            affinity: press.affinity,
        };
        assert_eq!(caret.offset, text.len());
        let rect = caret_rect(&paragraph, text, caret, 20.0, 1.0);
        assert!(
            (rect.left - right).abs() < 1.5,
            "caret at {} instead of {right}",
            rect.left
        );

        let stored = Anchor {
            position: caret.offset,
            boundary: boundaries.existing_anchor(&paragraph, text, caret, |offset| offset),
        };
        let mut field = TextInputField::new((), text.into(), false);
        let (drag, _) = ClickCount::Single.begin(press, Some(stored), &mut field.input);
        // The first internal caret on the way back selects just the first
        // Hebrew letter. Shift-drag must resolve the already-stored anchor
        // the same way as a fresh mouse press at this boundary.
        let inside = (0..right as i32)
            .map(|x| hit(x as f32))
            .find(|h| h.caret == "abcא".len())
            .unwrap();
        let selected = drag.extend(caret.offset, inside, &mut field.input);
        assert_eq!(&text[selected.anchor..selected.focus], "א");
    }

    #[test]
    fn blink_drag_from_either_end_of_a_trailing_hebrew_run() {
        // Blink web_tests/editing/selection/select-bidi-run.html, sample 1.
        assert_eq!(
            sweep("abcאבג", TextDirection::LTR, false),
            [(6, 6), (3, 4), (3, 5), (6, 3), (6, 2), (6, 1), (6, 0)]
        );
        assert_eq!(
            sweep("abcאבג", TextDirection::LTR, true),
            [(0, 0), (0, 1), (0, 2), (0, 3), (0, 5), (0, 4), (0, 6)]
        );
    }

    #[test]
    fn drag_across_nested_digits_matches_blinks_primary_and_opposing_paragraphs() {
        let text = "אבג 123";
        assert_eq!(
            sweep(text, TextDirection::LTR, true),
            [
                (4, 4),
                (4, 5),
                (4, 6),
                (4, 7),
                (4, 3),
                (4, 2),
                (4, 1),
                (4, 7)
            ]
        );
        assert_eq!(
            sweep(text, TextDirection::LTR, false),
            [
                (7, 7),
                (0, 1),
                (0, 2),
                (0, 3),
                (7, 7),
                (0, 6),
                (0, 5),
                (7, 4)
            ]
        );
        assert_eq!(
            sweep(text, TextDirection::RTL, true),
            [
                (7, 7),
                (4, 5),
                (4, 6),
                (7, 4),
                (7, 3),
                (7, 2),
                (7, 1),
                (7, 0)
            ]
        );
    }
    #[test]
    fn chromium_drag_reinterprets_both_ends_of_an_explicit_rtl_line() {
        let text = "abc אבג def";
        assert_eq!(
            sweep(text, TextDirection::RTL, false),
            [
                (0, 0),
                (3, 2),
                (3, 1),
                (0, 3),
                (0, 4),
                (0, 5),
                (0, 6),
                (0, 7),
                (0, 8),
                (0, 10),
                (0, 9),
                (0, 11)
            ]
        );
        assert_eq!(
            sweep(text, TextDirection::RTL, true),
            [
                (11, 11),
                (8, 9),
                (8, 10),
                (11, 8),
                (11, 7),
                (11, 6),
                (11, 5),
                (11, 4),
                (11, 3),
                (11, 1),
                (11, 2),
                (11, 0)
            ]
        );
    }

    #[test]
    fn chromium_drag_across_an_interior_hebrew_run_in_ltr_text() {
        // Sweep from the left: the anchor starts in the paragraph's base run.
        assert_eq!(
            sweep("abc אבג def", TextDirection::LTR, true),
            [
                (0, 0),
                (0, 1),
                (0, 2),
                (0, 3),
                (0, 4),
                (0, 6),
                (0, 5),
                (0, 7),
                (0, 8),
                (0, 9),
                (0, 10),
                (0, 11)
            ]
        );
    }

    #[test]
    fn chromium_drag_after_a_direction_mark_uses_the_visible_latin_edge() {
        assert_eq!(
            sweep("\u{200f}abc אבג def", TextDirection::RTL, false),
            [
                (1, 1),
                (4, 3),
                (4, 2),
                (1, 4),
                (1, 5),
                (1, 6),
                (1, 7),
                (1, 8),
                (1, 9),
                (1, 11),
                (1, 10),
                (1, 12)
            ]
        );
    }
}
