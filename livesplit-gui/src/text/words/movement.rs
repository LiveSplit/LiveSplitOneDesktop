//! Word movement as Blink computes it: a scan over the word-break candidates
//! of a text that inspects the characters on either side of each one.
//!
//! This is a port of `PreviousWordPositionInternal` and
//! `NextWordPositionInternal` with the predicates they use, from Chromium's
//! `third_party/blink/renderer/core/editing/position_units_word.cc` at
//! revision `7f64509eea9cbe5ed3a4c09ff1ddd77bef97cc24`. That file is
//! copyright 2004-2009 Apple Inc. and 2017 The Chromium Authors and used under
//! their BSD-style licenses. It replaces an
//! approximation over classified runs, which missed cases where the scan's
//! character tests and a run's classification disagree (a zero-width space
//! after `foo_`, a Devanagari vowel sign ending a word, an underscore between
//! punctuation).
//!
//! The candidates come from ICU4X instead of ICU4C (see the parent module),
//! and the character tests use ICU4X's Unicode properties with ICU4C's
//! definitions: alphanumeric is a letter or a decimal digit (`u_isalnum`),
//! printable is anything outside the general categories C* (`u_isprint`).
//! Blink inspects UTF-16 code units, so a character outside the Basic
//! Multilingual Plane counts as a surrogate there: punctuation-like and never
//! alphanumeric, whatever its category. The port keeps that, so a
//! mathematical letter such as U+1D400 moves as Blink moves.
//!
//! Each candidate's character tests are computed once per analysis, so a
//! movement only walks the candidates. The module owns no text; offsets are
//! UTF-8 byte offsets of the analyzed text.

use crate::text::words::is_line_break;
use icu_properties::{
    CodePointMapData,
    props::{BidiClass, GeneralCategory, GeneralCategoryGroup, GraphemeClusterBreak},
};

bitflags::bitflags! {
    /// What Blink's tests say about one UTF-16 code unit.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    struct Traits: u8 {
        /// `unicode::IsAlphanumeric`: a letter or a decimal digit.
        const ALPHANUMERIC = 1 << 0;
        /// `IsWordBoundary`: punctuation, a symbol or a surrogate, which the
        /// scan accumulates into one stop.
        const WORD_BOUNDARY = 1 << 1;
        /// `IsWordBreak`: anything printable but whitespace, a surrogate, a
        /// line break or an underscore, which the scan stops next to.
        const WORD_BREAK = 1 << 2;
        /// `IsLineBreak`: LF or CR.
        const LINE_BREAK = 1 << 3;
        /// The editing `IsWhitespace`: space, tab, LF or no-break space.
        const WHITESPACE = 1 << 4;
    }
}

/// A word-break candidate and the code units around it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Candidate {
    offset: usize,
    /// The code unit starting at the candidate (Blink's `text[runner]`);
    /// none at the end of the text, where Blink reads a NUL.
    at: Traits,
    /// The code unit ending at the candidate (`text[runner - 1]`).
    before: Traits,
    /// Where Windows' forward movement lands for this candidate, past
    /// following whitespace but not past a line break
    /// (`SkipWhitespaceIfNeeded`), and past any marks that join the last
    /// whitespace character (see `skip_whitespace`).
    skip_to: usize,
}

/// The candidates of `text` at `boundaries`, ICU's ascending word boundaries
/// from 0 to the text's length, replacing the contents of `candidates`.
pub(crate) fn analyze(text: &str, boundaries: &[usize], candidates: &mut Vec<Candidate>) {
    let categories = CodePointMapData::<GeneralCategory>::new();
    let traits = |unit: Option<char>| match unit {
        // Blink reads NUL past the end, a control character.
        None => Traits::empty(),
        Some(character) if u32::from(character) > 0xFFFF => {
            Traits::WORD_BOUNDARY | Traits::WORD_BREAK
        }
        Some(character) => {
            let category = categories.get(character);
            let line_break = is_line_break(character);
            let whitespace = is_whitespace(character);
            let printable = !GeneralCategoryGroup::Other.contains(category);
            let mut traits = Traits::empty();
            traits.set(
                Traits::ALPHANUMERIC,
                GeneralCategoryGroup::Letter.contains(category)
                    || category == GeneralCategory::DecimalNumber,
            );
            traits.set(
                Traits::WORD_BOUNDARY,
                GeneralCategoryGroup::Punctuation.contains(category)
                    || GeneralCategoryGroup::Symbol.contains(category),
            );
            traits.set(
                Traits::WORD_BREAK,
                (printable && !whitespace) || line_break || character == '_',
            );
            traits.set(Traits::LINE_BREAK, line_break);
            traits.set(Traits::WHITESPACE, whitespace);
            traits
        }
    };

    candidates.clear();
    candidates.extend(boundaries.iter().map(|&offset| Candidate {
        offset,
        at: traits(text[offset..].chars().next()),
        before: traits(text[..offset].chars().next_back()),
        skip_to: offset,
    }));
    skip_whitespace(text, candidates);
}

/// Where backward word movement from `offset` lands
/// (`PreviousWordPositionInternal`): the nearest candidate before it with a
/// word or line break after it, or the start of the punctuation run that
/// ends there. All platforms agree.
pub(crate) fn previous(candidates: &[Candidate], offset: usize) -> usize {
    let before = candidates.partition_point(|candidate| candidate.offset < offset);
    let mut punctuation = None;

    for candidate in candidates[..before].iter().rev() {
        // Accumulate punctuation, symbols and surrogates, unless they follow
        // a letter or digit directly.
        if candidate.at.contains(Traits::WORD_BOUNDARY) {
            if candidate.before.contains(Traits::ALPHANUMERIC) {
                return candidate.offset;
            }

            punctuation = Some(candidate.offset);
            continue;
        }

        if let Some(punctuation) = punctuation {
            return punctuation;
        }

        if candidate.at.contains(Traits::WORD_BREAK) {
            return candidate.offset;
        }
    }

    0
}

/// Where forward word movement from `offset` lands
/// (`NextWordPositionInternal`) in a text `len` bytes long. Windows
/// (`skip_spaces`) lands past the whitespace after a word, stops at
/// punctuation that follows whitespace, and stops before a line break.
pub(crate) fn next(
    candidates: &[Candidate],
    len: usize,
    offset: usize,
    skip_spaces: bool,
) -> usize {
    if offset >= len {
        return len;
    }

    let land = |candidate: &Candidate| {
        if skip_spaces {
            candidate.skip_to
        } else {
            candidate.offset
        }
    };
    let after = candidates.partition_point(|candidate| candidate.offset <= offset);
    // Windows: punctuation that follows whitespace, which is a stop of its
    // own even when more punctuation or a line break follows.
    let mut punctuation: Option<&Candidate> = None;

    for candidate in &candidates[after..] {
        let inside = candidate.offset < len;

        if candidate.at.contains(Traits::LINE_BREAK) {
            return land(punctuation.unwrap_or(candidate));
        }

        if inside && candidate.at.contains(Traits::WORD_BOUNDARY) {
            if candidate.before.contains(Traits::ALPHANUMERIC) {
                return land(candidate);
            }

            if skip_spaces && punctuation.is_none() && candidate.before.contains(Traits::WHITESPACE)
            {
                punctuation = Some(candidate);
            }

            continue;
        }

        if let Some(punctuation) = punctuation {
            return land(punctuation);
        }

        // Stop after a word, punctuation or line break, and on Windows also
        // after whitespace that a word or punctuation follows.
        if inside
            && (candidate.before.contains(Traits::WORD_BREAK)
                || (skip_spaces
                    && candidate.before.contains(Traits::WHITESPACE)
                    && candidate.at.contains(Traits::WORD_BREAK)))
        {
            return land(candidate);
        }
    }

    len
}

/// Set each candidate's `skip_to`: the first offset from the candidate that
/// is not whitespace, or that is a line break, or the candidate itself if
/// only whitespace follows. Blink counts characters of the bidirectional
/// class WS as whitespace here too.
///
/// A combining mark or joiner after whitespace extends the whitespace's
/// character (grapheme cluster rules GB9 and GB9a), so stopping before it
/// would split that character, and deleting a word up to it would leave the
/// mark behind. Blink canonicalizes the scan's result to a whole character;
/// here the stop moves past such marks. After a tab or another control
/// character the marks form a character of their own (GB4), so the stop stays
/// before them.
///
/// One pass from the text's end serves all candidates: a run of whitespace
/// has a candidate at each character, and scanning forward from each would
/// cost the square of the run's length.
fn skip_whitespace(text: &str, candidates: &mut [Candidate]) {
    let bidi = CodePointMapData::<BidiClass>::new();
    let clusters = CodePointMapData::<GraphemeClusterBreak>::new();
    let skippable = |character: char| {
        (is_whitespace(character) || bidi.get(character) == BidiClass::WhiteSpace)
            && !is_line_break(character)
    };
    let extends = |character: char| {
        matches!(
            clusters.get(character),
            GraphemeClusterBreak::Extend
                | GraphemeClusterBreak::ZWJ
                | GraphemeClusterBreak::SpacingMark
        )
    };

    // Grapheme cluster rule GB4 breaks after a control, CR or LF whatever
    // follows, so a mark after a tab is a character of its own.
    let joins_marks = |character: char| {
        !matches!(
            clusters.get(character),
            GraphemeClusterBreak::Control | GraphemeClusterBreak::CR | GraphemeClusterBreak::LF
        )
    };

    let mut characters = text.char_indices().rev().peekable();
    // The nearest stop at or after the characters passed so far; the end of
    // the run of marks starting at the last character passed; and, while the
    // stop is the start of such a run, its end, until the character before it
    // decides whether the run belongs to that character.
    let mut stop = None;
    let mut marks_end = text.len();
    let mut stop_marks_end = None;

    for candidate in candidates.iter_mut().rev() {
        while let Some(&(index, character)) = characters.peek()
            && index >= candidate.offset
        {
            if !extends(character) {
                marks_end = index;
            }

            if !skippable(character) {
                stop = Some(index);
                stop_marks_end = extends(character).then_some(marks_end);
            } else if let Some(end) = stop_marks_end.take()
                && joins_marks(character)
            {
                // The marks extend this whitespace character: the stop moves
                // past them rather than into it.
                stop = Some(end);
            }

            characters.next();
        }

        candidate.skip_to = stop.unwrap_or(candidate.offset);
    }
}

/// The editing `IsWhitespace`.
fn is_whitespace(character: char) -> bool {
    matches!(character, ' ' | '\t' | '\n' | '\u{A0}')
}
