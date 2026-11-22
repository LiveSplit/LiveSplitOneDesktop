//! Order editable-field suggestions and compute inline prefix completions.
//! Preserve the caller's spelling and resolve an exact choice before offering a suffix.

use crate::text::editor::SuggestionOrder;
use livesplit_core::run::editor::FuzzyList;
use std::collections::HashMap;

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
