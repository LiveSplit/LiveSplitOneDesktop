//! Grapheme, byte and UTF-16 boundaries shared by editable and document text.
//! Callers use UTF-8 offsets into the original string. Conversions clamp invalid positions.

use icu_segmenter::GraphemeClusterSegmenter;
use std::ops::Range;

/// The boundaries of `text`'s user-perceived characters (extended grapheme
/// clusters), ascending from 0 to its length. They come from ICU4X like word
/// boundaries (`crate::text::words`), so both agree on the same Unicode version.
/// The segmenter borrows compiled-in data and allocates nothing.
pub(crate) fn grapheme_boundaries(text: &str) -> impl Iterator<Item = usize> + '_ {
    GraphemeClusterSegmenter::new().segment_str(text)
}

/// `text`'s user-perceived characters, in order.
pub(crate) fn graphemes(text: &str) -> impl Iterator<Item = &str> + '_ {
    let mut boundaries = grapheme_boundaries(text);
    let mut start = boundaries.next().unwrap_or(0);
    boundaries.map(move |end| {
        let grapheme = &text[start..end];
        start = end;
        grapheme
    })
}

pub(crate) fn previous_grapheme_boundary(text: &str, index: usize) -> usize {
    grapheme_boundaries(text)
        .take_while(|&boundary| boundary < index)
        .last()
        .unwrap_or(0)
}

pub(crate) fn next_grapheme_boundary(text: &str, index: usize) -> usize {
    if index >= text.len() {
        return text.len();
    }

    grapheme_boundaries(text)
        .find(|&boundary| boundary > index)
        .unwrap_or(text.len())
}

pub(crate) fn utf16_to_utf8(text: &str, utf16_index: usize) -> usize {
    walk_to_utf16(text, (0, 0), utf16_index).0
}

/// Convert `utf16_index` to a UTF-8 offset, walking from `from`, a known pair
/// of UTF-8 and UTF-16 offsets of the same character boundary at or before
/// it, and return the boundary reached with its UTF-16 offset. An index inside
/// a surrogate pair rounds down to the start of its character; one past the
/// end clamps to the text's length.
pub(crate) fn walk_to_utf16(
    text: &str,
    from: (usize, usize),
    utf16_index: usize,
) -> (usize, usize) {
    let (utf8_start, mut utf16_count) = from;

    if utf16_index <= utf16_count {
        return from;
    }

    for (index, ch) in text[utf8_start..].char_indices() {
        let utf8_index = utf8_start + index;
        let next_utf16_count = utf16_count + ch.len_utf16();

        if utf16_index < next_utf16_count {
            return (utf8_index, utf16_count);
        }

        if utf16_index == next_utf16_count {
            return (utf8_index + ch.len_utf8(), next_utf16_count);
        }

        utf16_count = next_utf16_count;
    }

    (text.len(), utf16_count)
}

pub(crate) fn utf8_to_utf16(text: &str, utf8_index: usize) -> usize {
    let utf8_index = clamp_to_char_boundary(text, utf8_index);
    text[..utf8_index].encode_utf16().count()
}

pub(crate) fn utf8_range_to_utf16(text: &str, range: Range<usize>) -> Range<usize> {
    utf8_to_utf16(text, range.start)..utf8_to_utf16(text, range.end)
}

pub(crate) fn clamp_to_char_boundary(text: &str, index: usize) -> usize {
    if index >= text.len() {
        return text.len();
    }

    if text.is_char_boundary(index) {
        return index;
    }

    let mut clamped = index;

    while clamped > 0 && !text.is_char_boundary(clamped) {
        clamped -= 1;
    }

    clamped
}
