//! Word analysis of one text, and the word movements editing builds on it.
//!
//! A platform provider (`platform::words`) reports where its word units begin
//! and end. This module normalizes those units into words, punctuation, spaces
//! and line breaks and answers movement questions about them. It owns no text,
//! focus, selection or history: callers pass offsets in and apply the results.
//! Offsets are UTF-8 byte offsets on character boundaries of the analyzed text.
//!
//! The operations follow Chromium's Blink, the reference for how text editing
//! behaves on each platform. Blink scans ICU's word-break candidates and
//! inspects the characters around each one
//! (`third_party/blink/renderer/core/editing/position_units_word.cc`): it stops
//! at a word, accumulates adjacent punctuation and symbols (`...`, `((()))`,
//! emoji sequences) into one stop, never stops in whitespace and treats every
//! line break as a stop of its own. Expressed over the runs built here, its
//! movements reduce to the three rules in `previous` and `next`, and the tests
//! mirror the expectations of Blink's `visible_units_word_test.cc`.
//!
//! The words themselves come from the platform. Exact equivalence with
//! Chromium's ICU data is deliberately not a goal; native segmentation (for
//! example a language's dictionary on Windows) may legitimately differ.

// Only the portable field engine analyzes a changing value repeatedly; native
// fields (macOS) segment their text themselves.
#[cfg(not(native_text))]
mod cache;
#[cfg(test)]
mod tests;

use crate::graphics::text::Affinity;
#[cfg(not(native_text))]
pub(crate) use cache::Cache;
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

/// How the platform's text controls move and select by words. The constants
/// live with each backend (`platform::words::POLICY`); tests pass both.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Policy {
    /// Forward movement lands on the start of the next word, past the spaces
    /// after the current one (Windows), rather than on the current word's end.
    /// Blink: `EditingBehavior::ShouldSkipSpaceWhenMovingRight`.
    pub skip_spaces_forward: bool,
    /// Double-click selects the spaces after a word, but no line break. Blink:
    /// `AdjustSelectionWithTrailingWhitespace`.
    pub select_trailing_spaces: bool,
    /// Extending a selection by words may move its focus across the anchor in
    /// one step. macOS first collapses back onto the anchor instead. Blink:
    /// `EditingBehavior::ShouldExtendSelectionByWordOrLineAcrossCaret`.
    pub extend_across_anchor: bool,
}

impl Policy {
    /// The focus after extending a selection from `focus` towards `target`.
    /// Positions are generic so that documents can use their own ordered
    /// positions instead of offsets into one text.
    pub fn extended_focus<T: Ord + Copy>(self, anchor: T, focus: T, target: T) -> T {
        let crosses = (focus < anchor && anchor < target) || (target < anchor && anchor < focus);

        if crosses && !self.extend_across_anchor {
            anchor
        } else {
            target
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// Contains a letter, digit or underscore, such as `can't` or `32.3`.
    Word,
    /// Punctuation, symbols and emoji, merged with adjacent ones.
    Punctuation,
    /// Whitespace other than line breaks, merged with adjacent whitespace.
    Space,
    /// One line break; CRLF counts as one.
    LineBreak,
}

impl Kind {
    /// Blink accumulates punctuation runs and never stops inside whitespace,
    /// whereas every word and every line break is a stop of its own: CJK
    /// ideographs that a provider reports as separate words stay separate.
    fn merges(self) -> bool {
        matches!(self, Self::Punctuation | Self::Space)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Run {
    range: Range<usize>,
    kind: Kind,
}

/// The runs of one text, in order and covering it completely.
#[derive(Debug, Default)]
pub(crate) struct Words {
    runs: Vec<Run>,
    len: usize,
    /// Scratch space for the provider's boundaries, kept so that analyzing
    /// another text reuses its capacity.
    boundaries: Vec<usize>,
}

impl Words {
    /// Analyze `text` with the platform's word provider.
    pub fn new(text: &str) -> Self {
        let mut words = Self::default();
        words.analyze(text);
        words
    }

    /// Replace the analysis with one of `text`, reusing the allocations.
    pub fn analyze(&mut self, text: &str) {
        let mut boundaries = std::mem::take(&mut self.boundaries);
        boundaries.clear();
        crate::platform::words::boundaries(text, &mut boundaries);
        self.build(text, &mut boundaries);
        self.boundaries = boundaries;
    }

    /// Normalize a provider's unit boundaries. Boundaries may come in any
    /// order, repeat, or leave gaps; every piece between two of them is
    /// classified, so the runs always cover the whole text. A boundary inside
    /// a character would make every later offset invalid, so it is dropped.
    fn build(&mut self, text: &str, boundaries: &mut Vec<usize>) {
        self.runs.clear();
        self.len = text.len();

        boundaries.retain(|&boundary| text.is_char_boundary(boundary));
        boundaries.extend([0, text.len()]);
        boundaries.sort_unstable();
        boundaries.dedup();

        for unit in boundaries.windows(2) {
            self.push_unit(text, unit[0]..unit[1]);
        }
    }

    /// Split one provider unit at whitespace and line breaks. Providers may
    /// fold the spaces after a word into its unit (Windows reports `alpha `),
    /// and a unit may even span a line break (`abc\n `), which must stay a stop.
    fn push_unit(&mut self, text: &str, unit: Range<usize>) {
        let mut content_start = None;
        let mut chars = text[unit.clone()].char_indices().peekable();

        while let Some((index, character)) = chars.next() {
            let index = unit.start + index;

            if !character.is_whitespace() {
                content_start.get_or_insert(index);
                continue;
            }

            if let Some(start) = content_start.take() {
                self.push_content(text, start..index);
            }

            if is_line_break(character) {
                let mut end = index + character.len_utf8();

                if character == '\r' && chars.next_if(|&(_, next)| next == '\n').is_some() {
                    end += 1;
                }

                self.push(index..end, Kind::LineBreak);
            } else {
                self.push(index..index + character.len_utf8(), Kind::Space);
            }
        }

        if let Some(start) = content_start {
            self.push_content(text, start..unit.end);
        }
    }

    fn push_content(&mut self, text: &str, range: Range<usize>) {
        let kind = if text[range.clone()]
            .chars()
            .any(|character| character.is_alphanumeric() || character == '_')
        {
            Kind::Word
        } else {
            Kind::Punctuation
        };
        self.push(range, kind);
    }

    fn push(&mut self, range: Range<usize>, kind: Kind) {
        if let Some(last) = self.runs.last_mut()
            && last.kind == kind
            && kind.merges()
        {
            last.range.end = range.end;
        } else {
            self.runs.push(Run { range, kind });
        }
    }

    /// Where backward word movement from `offset` lands: the start of the
    /// nearest word, punctuation run or line break that starts before it.
    /// All Blink platforms agree on this.
    pub fn previous(&self, offset: usize) -> usize {
        let before = self.runs.partition_point(|run| run.range.start < offset);
        self.runs[..before]
            .iter()
            .rev()
            .find(|run| run.kind != Kind::Space)
            .map_or(0, |run| run.range.start)
    }

    /// Where forward word movement from `offset` lands. Windows moves to the
    /// start of the next stop, which skips the spaces after a word but stops
    /// before a line break. Other platforms move to the end of the current or
    /// next stop, so moving forward and backward lands on different sides.
    pub fn next(&self, offset: usize, policy: Policy) -> usize {
        let stop = if policy.skip_spaces_forward {
            let after = self.runs.partition_point(|run| run.range.start <= offset);
            self.runs[after..]
                .iter()
                .find(|run| run.kind != Kind::Space)
                .map(|run| run.range.start)
        } else {
            let after = self.runs.partition_point(|run| run.range.end <= offset);
            self.runs[after..]
                .iter()
                .find(|run| run.kind != Kind::Space)
                .map(|run| run.range.end)
        };
        stop.unwrap_or(self.len)
    }

    /// The run a pointer at `offset` points into. An upstream hit lies past
    /// the middle of the character before `offset` (the hit tests of both
    /// renderers report it that way), so that character is the one under the
    /// pointer. A line break or the end of the text stands for the space
    /// right of a line's last character and means the run before it, as for
    /// Blink's paragraph ends (`SelectionAdjuster::ChooseWordSide`). An empty
    /// line has no such run.
    fn run_at(&self, offset: usize, affinity: Affinity) -> Option<usize> {
        let character = match affinity {
            Affinity::Upstream if offset > 0 => offset - 1,
            _ => offset,
        };
        let index = self.runs.partition_point(|run| run.range.end <= character);

        match self.runs.get(index) {
            Some(run) if run.kind != Kind::LineBreak => Some(index),
            _ => index
                .checked_sub(1)
                .filter(|&before| self.runs[before].kind != Kind::LineBreak),
        }
    }

    /// The word, punctuation run or whitespace under a pointer, which a
    /// word-granular drag extends a selection by. An empty line selects
    /// nothing and returns the collapsed `offset`.
    pub fn unit_at(&self, offset: usize, affinity: Affinity) -> Range<usize> {
        self.run_at(offset, affinity)
            .map_or(offset..offset, |index| self.runs[index].range.clone())
    }

    /// What a double-click at a pointer selects: its unit, and on Windows the
    /// spaces after a word or punctuation run. Blink appends them only to the
    /// initial selection, not while dragging, and never crosses a line break.
    pub fn selection_at(&self, offset: usize, affinity: Affinity, policy: Policy) -> Range<usize> {
        let Some(index) = self.run_at(offset, affinity) else {
            return offset..offset;
        };
        let run = &self.runs[index];
        let mut range = run.range.clone();

        if policy.select_trailing_spaces
            && matches!(run.kind, Kind::Word | Kind::Punctuation)
            && let Some(next) = self.runs.get(index + 1)
            && next.kind == Kind::Space
        {
            range.end = next.range.end;
        }

        range
    }
}

/// The selection while dragging from a word or paragraph selected by a
/// double- or triple-click, as `(anchor, focus)`: the initial selection
/// stays selected, and the unit under the pointer is added on its side.
/// Dragging before the initial selection anchors at its end, as Blink's
/// `ExtendSelectionAsDirectional` does. Positions are generic so that
/// documents can use their own ordered positions.
pub(crate) fn drag_by_units<T: Ord + Copy>(initial: Range<T>, unit: Range<T>) -> (T, T) {
    if unit.start < initial.start {
        (initial.end, unit.start)
    } else {
        (initial.start, unit.end.max(initial.end))
    }
}

/// Unicode's default word boundaries (UAX #29), the provider wherever no
/// native text service is used. It keeps contractions (`can't`) and decimal
/// numbers (`32.3`) together but has no dictionary for scripts written without
/// spaces: each CJK ideograph is a word of its own.
pub(crate) fn unicode_boundaries(text: &str, boundaries: &mut Vec<usize>) {
    boundaries.extend(text.split_word_bound_indices().map(|(start, _)| start));
}

/// Line breaks are stops of their own. Fields normalize pasted line endings to
/// LF, but Markdown and providers may still report CR, CRLF or the Unicode
/// line and paragraph separators.
fn is_line_break(character: char) -> bool {
    matches!(character, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}
