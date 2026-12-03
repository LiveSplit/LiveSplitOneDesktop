//! Word analysis of one text, and the word movements editing builds on it.
//!
//! ICU4X's word segmenter reports where word units begin and end. This module
//! answers movement and selection questions about them under the platform's
//! policy (`text::words::platform_policy`). It owns no text, focus, selection or history:
//! callers pass offsets in and apply the results. Offsets are UTF-8 byte
//! offsets on character boundaries of the analyzed text.
//!
//! The operations follow Chromium's Blink, the reference for how text editing
//! behaves on each platform. Blink scans ICU's word-break candidates and
//! inspects the characters around each one
//! (`third_party/blink/renderer/core/editing/position_units_word.cc`): it stops
//! at a word, accumulates adjacent punctuation and symbols (`...`, `((()))`,
//! emoji sequences) into one stop, never stops in whitespace and treats every
//! LF or CR as a stop of its own. Word movement ports that scan (`movement`).
//! Double-click and word-granular drags select the units built here: words,
//! punctuation runs, spaces and line breaks. The tests mirror the
//! expectations of Blink's `visible_units_word_test.cc`.
//!
//! The words themselves come from ICU4X, the ICU project's Rust
//! implementation, with its dictionary for Chinese and Japanese and its LSTM
//! models for Thai, Lao, Khmer and Burmese. On a corpus of 45 game, category
//! and split names in every UI language, its words matched Chromium's
//! (ICU4C's) for 41; it differs where ICU4X ships newer dictionary data, and
//! its LSTM models can split Southeast Asian text differently from ICU4C's
//! dictionaries (`รถไฟฟ้า` is one word there, three here). Neither Unicode's
//! default rules (one word per ideograph or Thai letter, 36 of 45) nor
//! Windows' `SelectableWordsSegmenter` (no segmenter for most UI languages,
//! Korean split into syllables, 21 to 33) came close. Segmentation does not
//! depend on the UI language, as in ICU, so every platform and language
//! behaves the same.
//!
//! On macOS, native fields leave ordinary editing (moving, selecting and
//! deleting by words) to AppKit. This module still serves custom text
//! (selectable Markdown) and accepting inline completions by word, which the
//! application draws over the native field. The intended direction is that
//! all macOS text becomes AppKit text (see the TODO at the `icu_segmenter`
//! dependency).

// Only the portable field engine analyzes a changing value repeatedly; native
// fields (macOS) segment their text themselves.
#[cfg(not(native_text))]
mod cache;
mod movement;
#[cfg(test)]
mod tests;

pub(crate) mod platform_policy;

#[cfg(not(native_text))]
pub(crate) use cache::Cache;
use icu_segmenter::{GraphemeClusterSegmenter, WordSegmenter, options::WordBreakInvariantOptions};
use std::ops::Range;

/// How the platform's text controls move and select by words. The constants
/// live with each backend (`text::words::platform_policy::POLICY`); tests pass both.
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
    /// whereas every word and every line break is a stop of its own: adjacent
    /// Chinese or Japanese words without spaces between them stay separate.
    fn merges(self) -> bool {
        matches!(self, Self::Punctuation | Self::Space)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Run {
    range: Range<usize>,
    kind: Kind,
}

/// A multiple-click selects through `click_end`. Only the underlying unit
/// supplies anchors once the gesture becomes a word- or paragraph-wise drag.
pub(crate) struct ClickUnit<T> {
    pub unit: Range<T>,
    pub click_end: T,
}

impl<T: Copy> ClickUnit<T> {
    pub fn new(unit: Range<T>) -> Self {
        Self {
            click_end: unit.end,
            unit,
        }
    }
}

/// The analysis of one text: its selection units, in order and covering it
/// completely, and its word-break candidates for movement.
#[derive(Debug, Default)]
pub(crate) struct Words {
    runs: Vec<Run>,
    candidates: Vec<movement::Candidate>,
    len: usize,
    /// Scratch space for the segmenter's boundaries, kept so that analyzing
    /// another text reuses its capacity.
    boundaries: Vec<usize>,
}

impl Words {
    /// Analyze `text`.
    pub fn new(text: &str) -> Self {
        let mut words = Self::default();
        words.analyze(text);
        words
    }

    /// Replace the analysis with one of `text`, reusing the allocations.
    pub fn analyze(&mut self, text: &str) {
        let mut boundaries = std::mem::take(&mut self.boundaries);
        boundaries.clear();
        segment(text, &mut boundaries);
        self.build(text, &boundaries);
        movement::analyze(text, &boundaries, &mut self.candidates);
        self.boundaries = boundaries;
    }

    /// Classify the segments between ICU's boundaries, which are ascending
    /// character boundaries from 0 to the text's length, so the runs cover the
    /// whole text.
    fn build(&mut self, text: &str, boundaries: &[usize]) {
        self.runs.clear();
        self.len = text.len();

        for unit in boundaries.windows(2) {
            self.push_unit(text, unit[0]..unit[1]);
        }
    }

    /// Split one segment at whitespace and line breaks, which must stay
    /// stops of their own. ICU gives whitespace segments of their own, but a
    /// combining mark after a space joins the space's segment (UAX #29 rule
    /// WB4). Splitting by user-perceived characters keeps every stop on a
    /// character boundary: the space and its mark become one space, and CRLF
    /// stays one line break.
    fn push_unit(&mut self, text: &str, unit: Range<usize>) {
        let segment = &text[unit.clone()];
        let mut content_start = None;
        let mut boundaries = GraphemeClusterSegmenter::new().segment_str(segment);
        let mut start = boundaries.next().unwrap_or(0);

        for end in boundaries {
            let grapheme = unit.start + start..unit.start + end;
            let first = segment[start..end].chars().next();
            start = end;

            let Some(first) = first.filter(|first| first.is_whitespace()) else {
                content_start.get_or_insert(grapheme.start);
                continue;
            };

            if let Some(content) = content_start.take() {
                self.push_content(text, content..grapheme.start);
            }

            let kind = if is_line_break(first) {
                Kind::LineBreak
            } else {
                Kind::Space
            };
            self.push(grapheme, kind);
        }

        if let Some(content) = content_start {
            self.push_content(text, content..unit.end);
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

    /// Word starts for accessibility are independent of whether keyboard word
    /// movement on this platform stops before or after trailing whitespace.
    pub(crate) fn starts(&self) -> impl Iterator<Item = usize> + '_ {
        self.runs
            .iter()
            .filter(|r| r.kind != Kind::Space)
            .map(|r| r.range.start)
    }

    /// Where backward word movement from `offset` lands: the start of the
    /// nearest word, punctuation run or line break before it. All Blink
    /// platforms agree on this.
    pub fn previous(&self, offset: usize) -> usize {
        movement::previous(&self.candidates, offset)
    }

    /// Where forward word movement from `offset` lands. Windows moves to the
    /// start of the next stop, which skips the spaces after a word but stops
    /// before a line break. Other platforms move to the end of the current or
    /// next stop, so moving forward and backward lands on different sides.
    pub fn next(&self, offset: usize, policy: Policy) -> usize {
        movement::next(
            &self.candidates,
            self.len,
            offset,
            policy.skip_spaces_forward,
        )
    }

    /// The run of the character under a pointer, which starts at the byte
    /// offset `character` (or the text's end right of it; see
    /// `text_input::text::hit_offsets`). A line break or the end of the
    /// text stands for the space right of a line's last character and means
    /// the run before it, as for Blink's paragraph ends
    /// (`SelectionAdjuster::ChooseWordSide`). An empty line has no such run.
    fn run_at(&self, character: usize) -> Option<usize> {
        let index = self.runs.partition_point(|run| run.range.end <= character);

        match self.runs.get(index) {
            Some(run) if run.kind != Kind::LineBreak => Some(index),
            _ => index
                .checked_sub(1)
                .filter(|&before| self.runs[before].kind != Kind::LineBreak),
        }
    }

    /// The word, punctuation or whitespace unit at the resolved byte offset.
    /// The caller chooses the side of soft wraps from the shaped hit. An
    /// empty line returns a collapsed range.
    pub fn unit_at(&self, offset: usize) -> Range<usize> {
        self.run_at(offset)
            .map_or(offset..offset, |index| self.runs[index].range.clone())
    }

    /// What a double-click at a pointer selects: its unit, and on Windows the
    /// spaces after a word or punctuation run. Blink appends them only to the
    /// initial selection, not while dragging, and never crosses a line break.
    pub fn selection_at(&self, character: usize, policy: Policy) -> ClickUnit<usize> {
        let Some(index) = self.run_at(character) else {
            return ClickUnit::new(character..character);
        };
        let run = &self.runs[index];
        let mut selection = ClickUnit::new(run.range.clone());

        if policy.select_trailing_spaces
            && matches!(run.kind, Kind::Word | Kind::Punctuation)
            && let Some(next) = self.runs.get(index + 1)
            && next.kind == Kind::Space
        {
            selection.click_end = next.range.end;
        }

        selection
    }
}

/// Blink's `ExtendSelectionAsDirectional` compares the pointer's caret to
/// the current anchor. When the drag crosses it, the opposite edge of the
/// pressed unit becomes the anchor. Returning inside that unit therefore
/// preserves the drag's direction, including which end is the active caret.
pub(crate) fn drag_by_units<T: Ord + Copy>(
    pressed: Range<T>,
    anchor: T,
    caret: T,
    target: Range<T>,
) -> (T, T) {
    if caret < anchor {
        (pressed.end, target.start)
    } else {
        (pressed.start, target.end)
    }
}

/// Push ICU's word boundaries of `text`, as UTF-8 offsets. Contractions
/// (`can't`) and decimal numbers (`32.3`) stay together; scripts written
/// without spaces are split by dictionary (Chinese, Japanese) or LSTM model
/// (Thai, Lao, Khmer, Burmese). The segmenter borrows compiled-in data, so
/// creating it per analysis allocates nothing.
///
/// The LSTM models make those scripts far slower than the rest. Measured in
/// a release build on a desktop CPU (best of five warm runs of `Words::new`
/// on repeated text, allocations included, the first call's data loading
/// not): Thai and Lao take about 2.7 µs per character (19 ms for 7,000
/// characters, 190 ms for 70,000), Japanese about 0.055 µs and English about
/// 0.014 µs. The analysis runs synchronously on the first word movement or
/// double-click in a value or a Markdown block. A Markdown block's analysis
/// stays until the document changes; a field's is redone for the whole value
/// after every edit, so typing and moving or deleting by words alternately
/// pays it each time.
///
/// So a Thai field or block of a few thousand characters costs about a frame
/// per analysis, and longer ones stall input visibly: speedrun.com rules are
/// shown as Markdown without a limit on a block's length, and a long
/// paragraph or code block of Thai text there takes tens of milliseconds on
/// the first word movement or double-click in it. That is accepted for now,
/// since such text is rare in names and notes. Avoiding it would need
/// analysis limited to the text around the caret, or updated incrementally
/// after an edit, rather than moving the same work off the input path, where
/// the answer is needed at once.
fn segment(text: &str, boundaries: &mut Vec<usize>) {
    let segmenter = WordSegmenter::new_auto(WordBreakInvariantOptions::default());
    boundaries.extend(segmenter.segment_str(text));
}

/// Line breaks are stops of their own. Blink's `IsLineBreak` recognizes LF
/// and CR only (CRLF is one grapheme, so one stop); the Unicode line and
/// paragraph separators are ordinary printable characters for its word
/// movement (see `movement`). Fields normalize pasted line endings to LF,
/// but Markdown may still contain CR or CRLF.
fn is_line_break(character: char) -> bool {
    matches!(character, '\n' | '\r')
}
