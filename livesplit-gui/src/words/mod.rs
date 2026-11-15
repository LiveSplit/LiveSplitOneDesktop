//! Word analysis of one text, and the word movements editing builds on it.
//!
//! ICU4X's word segmenter reports where word units begin and end. This module
//! normalizes those units into words, punctuation, spaces and line breaks and
//! answers movement questions about them, under the platform's policy
//! (`platform::words`). It owns no text,
//! focus, selection or history: callers pass offsets in and apply the results.
//! Offsets are UTF-8 byte offsets on character boundaries of the analyzed text.
//!
//! The operations follow Chromium's Blink, the reference for how text editing
//! behaves on each platform. Blink scans ICU's word-break candidates and
//! inspects the characters around each one
//! (`third_party/blink/renderer/core/editing/position_units_word.cc`): it stops
//! at a word, accumulates adjacent punctuation and symbols (`...`, `((()))`,
//! emoji sequences) into one stop, never stops in whitespace and treats every
//! LF or CR as a stop of its own. Expressed over the runs built here, its
//! movements reduce to the rules in `previous` and `next`. The runs are an
//! approximation of Blink's character-by-character scan, not a port: the
//! tests mirror the expectations of Blink's `visible_units_word_test.cc`, and
//! input those cases do not cover may still move differently.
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
#[cfg(test)]
mod tests;

#[cfg(not(native_text))]
pub(crate) use cache::Cache;
use icu_segmenter::{GraphemeClusterSegmenter, WordSegmenter, options::WordBreakInvariantOptions};
use std::ops::Range;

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
    /// A punctuation run right after a word whose last character is no
    /// letter or digit, such as `...` in `foo_...bar`. Blink's forward scan
    /// stops between a word and punctuation only after an alphanumeric
    /// character (`IsAlphanumeric(text[runner - 1])`); otherwise it keeps
    /// accumulating, so forward movement treats the word and this run as one
    /// stop. Backward movement still stops at this run's start, as Blink's
    /// backward scan does.
    continues_word: bool,
}

/// The runs of one text, in order and covering it completely.
#[derive(Debug, Default)]
pub(crate) struct Words {
    runs: Vec<Run>,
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
        let continues_word = kind == Kind::Punctuation
            && self.runs.last().is_some_and(|last| {
                last.kind == Kind::Word
                    && last.range.end == range.start
                    && text[last.range.clone()]
                        .chars()
                        .next_back()
                        .is_some_and(|character| !character.is_alphanumeric())
            });
        self.push_run(range, kind, continues_word);
    }

    fn push(&mut self, range: Range<usize>, kind: Kind) {
        self.push_run(range, kind, false);
    }

    fn push_run(&mut self, range: Range<usize>, kind: Kind, continues_word: bool) {
        if let Some(last) = self.runs.last_mut()
            && last.kind == kind
            && kind.merges()
        {
            last.range.end = range.end;
        } else {
            self.runs.push(Run {
                range,
                kind,
                continues_word,
            });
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
                .find(|run| run.kind != Kind::Space && !run.continues_word)
                .map(|run| run.range.start)
        } else {
            let after = self.runs.partition_point(|run| run.range.end <= offset);
            self.runs[after..]
                .iter()
                .position(|run| run.kind != Kind::Space)
                .map(|found| {
                    // A punctuation run continuing the word moves its end.
                    let rest = &self.runs[after + found..];
                    let joined = 1 + rest[1..]
                        .iter()
                        .take_while(|run| run.continues_word)
                        .count();
                    rest[joined - 1].range.end
                })
        };
        stop.unwrap_or(self.len)
    }

    /// The run of the character under a pointer, which starts at the byte
    /// offset `character` (or the text's end right of it; see
    /// `text_input::text::character_at_hit`). A line break or the end of the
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

    /// The word, punctuation run or whitespace under a pointer, which a
    /// word-granular drag extends a selection by. An empty line selects
    /// nothing and returns the collapsed `character`.
    pub fn unit_at(&self, character: usize) -> Range<usize> {
        self.run_at(character)
            .map_or(character..character, |index| self.runs[index].range.clone())
    }

    /// What a double-click at a pointer selects: its unit, and on Windows the
    /// spaces after a word or punctuation run. Blink appends them only to the
    /// initial selection, not while dragging, and never crosses a line break.
    pub fn selection_at(&self, character: usize, policy: Policy) -> Range<usize> {
        let Some(index) = self.run_at(character) else {
            return character..character;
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

/// Push ICU's word boundaries of `text`, as UTF-8 offsets. Contractions
/// (`can't`) and decimal numbers (`32.3`) stay together; scripts written
/// without spaces are split by dictionary (Chinese, Japanese) or LSTM model
/// (Thai, Lao, Khmer, Burmese). The segmenter borrows compiled-in data, so
/// creating it per analysis allocates nothing.
///
/// The LSTM models make those scripts far slower than the rest. Measured in
/// a release build on a desktop CPU (best of five, `Words::new` on repeated
/// text): Thai and Lao take about 2.7 µs per character (19 ms for 7,000
/// characters, 190 ms for 70,000), Japanese about 0.055 µs and English about
/// 0.014 µs. The analysis runs synchronously on the first word movement or
/// double-click in a value or a Markdown block, then stays cached until the
/// text changes. A frame's budget therefore covers a few thousand Thai
/// characters per block or field, well beyond names, notes and help
/// paragraphs, so the analysis is not moved off the input path. Text that
/// large would need incremental analysis around the caret instead.
fn segment(text: &str, boundaries: &mut Vec<usize>) {
    let segmenter = WordSegmenter::new_auto(WordBreakInvariantOptions::default());
    boundaries.extend(segmenter.segment_str(text));
}

/// Line breaks are stops of their own. Blink's `IsLineBreak` recognizes LF
/// and CR only (CRLF is one grapheme, so one stop); the Unicode line and
/// paragraph separators are whitespace there, which word movement passes
/// over like spaces. Fields normalize pasted line endings to LF, but
/// Markdown may still contain CR or CRLF.
fn is_line_break(character: char) -> bool {
    matches!(character, '\n' | '\r')
}
