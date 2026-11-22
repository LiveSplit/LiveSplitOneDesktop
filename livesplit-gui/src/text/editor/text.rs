use crate::{
    graphics::{
        Rect,
        text::{Affinity, PositionWithAffinity},
    },
    text::editor::SuggestionOrder,
};
use icu_segmenter::GraphemeClusterSegmenter;
use livesplit_core::run::editor::FuzzyList;
use std::{collections::HashMap, ops::Range};

pub fn normalize_paste_text(text: &str, multiline: bool) -> String {
    if multiline {
        text.replace("\r\n", "\n").replace('\r', "\n")
    } else {
        text.lines().collect::<Vec<_>>().join(" ")
    }
}

/// The boundaries of `text`'s user-perceived characters (extended grapheme
/// clusters), ascending from 0 to its length. They come from ICU4X like word
/// boundaries (`crate::text::words`), so both agree on the same Unicode version.
/// The segmenter borrows compiled-in data and allocates nothing.
fn grapheme_boundaries(text: &str) -> impl Iterator<Item = usize> + '_ {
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
fn walk_to_utf16(text: &str, from: (usize, usize), utf16_index: usize) -> (usize, usize) {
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

/// What a paragraph hit means in `text`, as UTF-8 offsets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct HitOffsets {
    /// Where a caret placed at the hit goes.
    pub caret: usize,
    /// Where the character under the hit starts, or the text's length right
    /// of its end. An upstream hit lies past the middle of the character
    /// before the reported position, so that character is the one under the
    /// pointer.
    pub character: usize,
    /// Which line the caret belongs to at a soft wrap: the hit's affinity,
    /// unless the position was inside a character and rounded down to its
    /// start. That start is not the boundary the renderer meant, so the
    /// caret stands before the character there (downstream) rather than
    /// after the one before it.
    pub affinity: Affinity,
}

/// Convert a paragraph hit on `text`. The character's side is resolved in
/// the paragraph's own UTF-16 units before converting: a renderer may report
/// a position inside a surrogate pair (Skia does for some right-to-left
/// runs), which the conversion rounds down to the start of that character.
/// Stepping back after converting would then land one character too far, on
/// the character before it.
///
/// Both offsets come from one walk over the text, since the character never
/// starts after the caret: hit testing runs on every pointer move of a drag,
/// and the walk is linear in the text before the hit.
pub(crate) fn hit_offsets(text: &str, hit: PositionWithAffinity) -> HitOffsets {
    let position = usize::try_from(hit.position).unwrap_or(0);
    let character_unit = match hit.affinity {
        Affinity::Upstream => position.saturating_sub(1),
        Affinity::Downstream => position,
    };
    let character = walk_to_utf16(text, (0, 0), character_unit);
    let caret = walk_to_utf16(text, character, position);
    let affinity = if caret.1 == position {
        hit.affinity
    } else {
        Affinity::Downstream
    };

    HitOffsets {
        caret: caret.0,
        character: character.0,
        affinity,
    }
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

pub(crate) fn adjust_single_line_scroll(
    current_scroll: f32,
    caret_rect: Rect,
    viewport_width: f32,
    content_width: f32,
    scroll_padding: f32,
    caret_width: f32,
) -> f32 {
    let mut scroll = current_scroll.max(0.0);
    let visible_left = caret_rect.left - scroll;
    let visible_right = caret_rect.right - scroll;

    if visible_left < scroll_padding {
        scroll = (caret_rect.left - scroll_padding).max(0.0);
    }

    if visible_right > viewport_width - scroll_padding {
        scroll = (caret_rect.right - (viewport_width - scroll_padding)).max(0.0);
    }

    let max_scroll = (content_width + caret_width + scroll_padding - viewport_width).max(0.0);
    scroll.min(max_scroll)
}

/// Match a normalized prefix while retaining an offset in the original choice.
/// Lowercasing can change UTF-8 length (K → k) or expand one scalar (İ → i̇),
/// so the input's byte length cannot be used to slice the suggested spelling.
/// A prefix ending inside an expansion has no valid original boundary.
fn completion_prefix_end(value: &str, lower_prefix: &str) -> Option<usize> {
    // Game/category titles are commonly ASCII. Compare their borrowed bytes
    // without allocating a lowercase copy on every unchanged paint.
    if value.is_ascii() && lower_prefix.is_ascii() {
        return value
            .get(..lower_prefix.len())
            .filter(|prefix| prefix.eq_ignore_ascii_case(lower_prefix))
            .map(|_| lower_prefix.len());
    }

    let lower = value.to_lowercase();

    if lower == lower_prefix {
        return Some(value.len());
    }

    if !lower.starts_with(lower_prefix) {
        return None;
    }

    let mut normalized_length = 0;

    for (index, character) in value.char_indices() {
        normalized_length += character.to_lowercase().map(char::len_utf8).sum::<usize>();

        if normalized_length == lower_prefix.len() {
            return Some(index + character.len_utf8());
        }

        if normalized_length > lower_prefix.len() {
            return None;
        }
    }

    None
}

/// Pick the shortest case-insensitive prefix match, breaking ties by spelling.
/// An exact choice suppresses completion regardless of the popup's ordering.
pub(crate) fn order_suggestions<T>(
    items: &mut [T],
    input: &str,
    order: SuggestionOrder,
    value: impl Fn(&T) -> &str,
) {
    if order == SuggestionOrder::Alphabetical {
        // Compute each case-insensitive key once and keep ties stable.
        // The draft has no bearing on the order of a categorical list.
        items.sort_by_cached_key(|item| value(item).to_lowercase());
        return;
    }

    if input.is_empty() {
        return;
    }

    // Rank a bounded snapshot only when its popup is requested. Keep every
    // choice and leave tied or unranked items in catalogue order.
    let mut fuzzy = FuzzyList::new();
    for item in items.iter() {
        fuzzy.push(value(item));
    }

    let ordered = fuzzy.search_similar(input, items.len());
    let ranks = ordered
        .iter()
        .enumerate()
        .map(|(index, &name)| (name, index))
        .collect::<HashMap<_, _>>();
    items.sort_by_key(|item| ranks.get(value(item)).copied().unwrap_or(usize::MAX));
}

pub(crate) fn inline_completion<T>(
    typed: &str,
    items: impl IntoIterator<Item = T>,
    text: impl Fn(&T) -> &str,
) -> Option<(T, usize)> {
    if typed.is_empty() {
        return None;
    }

    let normalized = typed.to_lowercase();
    let mut best: Option<(T, usize, usize)> = None;
    for item in items {
        let candidate = text(&item);
        let Some(prefix_end) = completion_prefix_end(candidate, &normalized) else {
            continue;
        };
        if prefix_end == candidate.len() {
            return None;
        }

        let length = candidate.chars().count();
        if best.as_ref().is_none_or(|(current, _, current_length)| {
            (length, candidate) < (*current_length, text(current))
        }) {
            best = Some((item, prefix_end, length));
        }
    }

    best.map(|(item, prefix_end, _)| (item, prefix_end))
}

#[cfg(test)]
mod tests {
    use crate::{
        graphics::text::{Affinity, PositionWithAffinity},
        text::editor::text::{hit_offsets, utf16_to_utf8},
    };

    #[test]
    fn the_hit_side_picks_the_character_before_conversion() {
        // Two supplementary Adlam letters (two UTF-16 units each) after "x ".
        let text = "x \u{1E900}\u{1E901}";
        let hit = |position, affinity| {
            hit_offsets(text, PositionWithAffinity { position, affinity }).character
        };

        assert_eq!(hit(2, Affinity::Downstream), 2);
        assert_eq!(hit(4, Affinity::Upstream), 2);
        // A position inside the first letter's surrogate pair still names it.
        assert_eq!(hit(3, Affinity::Upstream), 2);
        assert_eq!(hit(3, Affinity::Downstream), 2);
        assert_eq!(hit(6, Affinity::Upstream), 6);
        assert_eq!(hit(6, Affinity::Downstream), text.len());
        assert_eq!(hit(0, Affinity::Upstream), 0);
    }

    #[test]
    fn a_hit_rounded_out_of_a_surrogate_pair_stands_before_its_character() {
        // Skia can report a position inside a supplementary letter's
        // surrogate pair. The caret rounds down to the letter's start, and
        // must stand before it rather than after the space before it.
        let text = "x \u{1E900}\u{1E901}";
        let offsets = |position, affinity| {
            let offsets = hit_offsets(text, PositionWithAffinity { position, affinity });
            (offsets.caret, offsets.affinity)
        };

        assert_eq!(offsets(3, Affinity::Upstream), (2, Affinity::Downstream));
        assert_eq!(offsets(3, Affinity::Downstream), (2, Affinity::Downstream));

        // At a real boundary the hit's own affinity stands.
        assert_eq!(offsets(4, Affinity::Upstream), (6, Affinity::Upstream));
        assert_eq!(offsets(2, Affinity::Upstream), (2, Affinity::Upstream));
    }

    #[test]
    fn one_walk_converts_the_caret_like_the_plain_conversion() {
        for text in ["", "x \u{1E900}\u{1E901}", "a\u{E9}\u{1F600}b"] {
            let units = text.encode_utf16().count();

            for position in 0..=units + 1 {
                for affinity in [Affinity::Upstream, Affinity::Downstream] {
                    let offsets = hit_offsets(
                        text,
                        PositionWithAffinity {
                            position: position as i32,
                            affinity,
                        },
                    );
                    assert_eq!(
                        offsets.caret,
                        utf16_to_utf8(text, position),
                        "{text:?} {position} {affinity:?}"
                    );
                    assert!(offsets.character <= offsets.caret);
                }
            }
        }
    }
}
