use skia_safe::Rect;
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

pub fn normalize_paste_text(text: &str, multiline: bool) -> String {
    if multiline {
        text.replace("\r\n", "\n").replace('\r', "\n")
    } else {
        text.lines().collect::<Vec<_>>().join(" ")
    }
}

pub(crate) fn previous_grapheme_boundary(text: &str, index: usize) -> usize {
    UnicodeSegmentation::grapheme_indices(text, true)
        .take_while(|(byte_index, _)| *byte_index < index)
        .map(|(byte_index, _)| byte_index)
        .last()
        .unwrap_or(0)
}

pub(crate) fn next_grapheme_boundary(text: &str, index: usize) -> usize {
    if index >= text.len() {
        return text.len();
    }

    UnicodeSegmentation::grapheme_indices(text, true)
        .map(|(byte_index, _)| byte_index)
        .find(|byte_index| *byte_index > index)
        .unwrap_or(text.len())
}

pub(crate) fn previous_word_boundary(text: &str, index: usize) -> usize {
    if index == 0 {
        return 0;
    }

    let mut cursor = clamp_to_char_boundary(text, index);

    while cursor > 0 {
        let previous = previous_grapheme_boundary(text, cursor);
        let Some(category) = grapheme_category(text, previous) else {
            return 0;
        };

        if category.is_whitespace() {
            cursor = previous;
            continue;
        }

        while cursor > 0 {
            let previous = previous_grapheme_boundary(text, cursor);

            if grapheme_category(text, previous) != Some(category) {
                break;
            }

            cursor = previous;
        }

        return cursor;
    }

    0
}

pub(crate) fn next_word_boundary(text: &str, index: usize) -> usize {
    let mut cursor = clamp_to_char_boundary(text, index);

    if cursor >= text.len() {
        return text.len();
    }

    if let Some(category) = grapheme_category(text, cursor)
        && !category.is_whitespace()
    {
        while cursor < text.len() {
            let next = next_grapheme_boundary(text, cursor);

            if next == cursor {
                break;
            }

            if grapheme_category(text, next) != Some(category) {
                cursor = next;
                break;
            }

            cursor = next;
        }
    }

    while cursor < text.len() {
        let Some(category) = grapheme_category(text, cursor) else {
            break;
        };

        if !category.is_whitespace() {
            break;
        }

        let next = next_grapheme_boundary(text, cursor);

        if next == cursor {
            break;
        }

        cursor = next;
    }

    cursor
}

pub(crate) fn line_boundary_range(text: &str, index: usize) -> Range<usize> {
    let index = clamp_to_char_boundary(text, index.min(text.len()));
    let start = text[..index].rfind('\n').map_or(0, |position| position + 1);
    let end = text[index..]
        .find('\n')
        .map_or(text.len(), |position| index + position);
    start..end
}

pub(crate) fn utf16_to_utf8(text: &str, utf16_index: usize) -> usize {
    if utf16_index == 0 {
        return 0;
    }

    let mut utf16_count = 0;

    for (utf8_index, ch) in text.char_indices() {
        let next_utf16_count = utf16_count + ch.len_utf16();

        if utf16_index < next_utf16_count {
            return utf8_index;
        }

        if utf16_index == next_utf16_count {
            return utf8_index + ch.len_utf8();
        }

        utf16_count = next_utf16_count;
    }

    text.len()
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum GraphemeCategory {
    Word,
    Whitespace,
    Other,
}

impl GraphemeCategory {
    fn is_whitespace(self) -> bool {
        matches!(self, Self::Whitespace)
    }
}

fn grapheme_category(text: &str, index: usize) -> Option<GraphemeCategory> {
    if index >= text.len() {
        return None;
    }

    let end = next_grapheme_boundary(text, index);
    let grapheme = &text[index..end];
    let ch = grapheme.chars().next()?;

    if ch.is_whitespace() {
        Some(GraphemeCategory::Whitespace)
    } else if ch.is_alphanumeric() || ch == '_' {
        Some(GraphemeCategory::Word)
    } else {
        Some(GraphemeCategory::Other)
    }
}
