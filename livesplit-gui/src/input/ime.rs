//! Input-method composition events as text inputs receive them.
//!
//! Backends translate their platform's composition protocol into these events.
//! Offsets are UTF-8 byte offsets into the event's own text, because every
//! text buffer in the GUI is UTF-8.

/// One step of an input-method composition.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Ime {
    /// The input method became active for the focused text input. Preedit
    /// and commit events may follow until `Disabled`.
    Enabled,
    /// Replace the composition shown at the caret. An empty string clears it.
    /// The optional range is the composition's caret or selection, as byte
    /// offsets into the text; None hides the caret.
    Preedit(String, Option<(usize, usize)>),
    /// Insert finished text at the caret, replacing any composition.
    Commit(String),
    /// Delete text around the caret or selection, in UTF-8 bytes, leaving the
    /// composition itself in place. The counts are measured from the edges of
    /// the selection in `surrounding`, the excerpt the input method computed
    /// the request against, which the field may have changed since; the
    /// selection goes as well.
    DeleteSurrounding {
        before_bytes: usize,
        after_bytes: usize,
        /// The input method's view of the field's excerpt: the one last sent
        /// to it, followed by its own edits since. None when the backend does
        /// not know it.
        surrounding: Option<ImeSurrounding>,
    },
    /// The input method became inactive; any composition is gone.
    Disabled,
}

bitflags::bitflags! {
    /// What the focused text input tells the input method about its content.
    /// Backends pass these hints along with the caret area and the excerpt
    /// the field shares ([`ImeSurrounding`]), which is empty for secrets.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
    pub struct ImeHint: u8 {
        /// No special handling.
        const NONE = 0;
        /// The content is private, such as a password or token: the input
        /// method must not learn from it, suggest it or keep it in history.
        const SENSITIVE_DATA = 1 << 0;
    }
}

/// The excerpt of a field's value an input method may read: text around the
/// selection, excluding the composition, with the caret and the selection's
/// other end as UTF-8 byte offsets into the excerpt.
///
/// Input methods use it to continue words, offer suggestions, reconvert text
/// and delete exactly what they mean to (`Ime::DeleteSurrounding`). Secret
/// fields share nothing: their excerpt is empty, so no credential reaches an
/// input method.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct ImeSurrounding {
    text: String,
    cursor: usize,
    anchor: usize,
}

impl ImeSurrounding {
    /// The longest excerpt in bytes. Wayland's text-input protocol limits a
    /// message to 4000 bytes, and winit requires the excerpt to be shorter.
    pub const MAX_BYTES: usize = 3999;

    /// An excerpt of `text` around the selection from `anchor` to `cursor`
    /// (byte offsets on character boundaries), at most [`Self::MAX_BYTES`]
    /// long. A longer value is cut to a window centered on the selection, at
    /// character boundaries, as Chromium does on Wayland; a selection longer
    /// than the limit shares nothing, since the input method could not place
    /// the caret. Only the portable engine's fields share text this way;
    /// native fields (macOS) are the input method's client themselves.
    #[cfg(any(not(native_text), test))]
    pub(crate) fn around_selection(text: &str, anchor: usize, cursor: usize) -> Self {
        Self::around_selection_without(text, 0..0, anchor, cursor)
    }

    /// Like [`Self::around_selection`], for `text` without the bytes in
    /// `gap` (character boundaries), such as the selection a composition
    /// replaces. `anchor` and `cursor` are offsets into the text without the
    /// gap. Only the excerpt is copied, so a long value costs no more than a
    /// short one.
    #[cfg(any(not(native_text), test))]
    pub(crate) fn around_selection_without(
        text: &str,
        gap: std::ops::Range<usize>,
        anchor: usize,
        cursor: usize,
    ) -> Self {
        let (start, end) = (anchor.min(cursor), anchor.max(cursor));

        if end - start > Self::MAX_BYTES {
            return Self::default();
        }

        // Offsets without the gap map to the text by skipping the gap.
        let len = text.len() - gap.len();
        let is_boundary = |offset: usize| {
            text.is_char_boundary(if offset <= gap.start {
                offset
            } else {
                offset + gap.len()
            })
        };
        let window = if len <= Self::MAX_BYTES {
            0..len
        } else {
            let center = start + (end - start) / 2;
            let half = Self::MAX_BYTES / 2;
            let first = center.saturating_sub(half).min(len - Self::MAX_BYTES);
            // Shrink inwards to character boundaries, which keeps the window
            // within the limit and the selection inside it.
            let mut window_start = first;
            while !is_boundary(window_start) {
                window_start += 1;
            }
            let mut window_end = first + Self::MAX_BYTES;
            while !is_boundary(window_end) {
                window_end -= 1;
            }
            window_start..window_end
        };

        let mut excerpt = String::with_capacity(window.len());
        if window.start < gap.start {
            excerpt.push_str(&text[window.start..window.end.min(gap.start)]);
        }
        if window.end > gap.start {
            let after = window.start.max(gap.start) + gap.len()..window.end + gap.len();
            excerpt.push_str(&text[after]);
        }

        Self {
            text: excerpt,
            cursor: cursor - window.start,
            anchor: anchor - window.start,
        }
    }

    /// An excerpt as a backend received it, or None if a position is not a
    /// character boundary within the text.
    pub fn new(text: String, cursor: usize, anchor: usize) -> Option<Self> {
        (text.is_char_boundary(cursor) && text.is_char_boundary(anchor)).then_some(Self {
            text,
            cursor,
            anchor,
        })
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn anchor(&self) -> usize {
        self.anchor
    }
}

#[cfg(test)]
mod tests {
    use crate::input::ImeSurrounding;

    #[test]
    fn short_values_are_shared_whole_with_the_selection() {
        let shared = ImeSurrounding::around_selection("foobar", 5, 3);
        assert_eq!(
            (shared.text(), shared.anchor(), shared.cursor()),
            ("foobar", 5, 3)
        );
    }

    #[test]
    fn long_values_share_a_window_centered_on_the_selection() {
        // Two-byte characters, so a centered window starts mid-character
        // unless it is snapped to boundaries.
        let text = "é".repeat(4000);
        let caret = 4001;
        let shared = ImeSurrounding::around_selection(&text, caret - 1, caret - 1);
        assert!(shared.text().len() <= ImeSurrounding::MAX_BYTES);
        assert!(shared.text().chars().all(|c| c == 'é'));
        let start = caret - 1 - shared.cursor();
        assert_eq!(&text[start..start + shared.text().len()], shared.text());
        assert!((caret - 1).abs_diff(start + shared.text().len() / 2) <= 2);

        // Near either end, the window stays inside the text.
        let at_start = ImeSurrounding::around_selection(&text, 0, 0);
        assert_eq!(at_start.cursor(), 0);
        let at_end = ImeSurrounding::around_selection(&text, text.len(), text.len());
        assert_eq!(at_end.cursor(), at_end.text().len());
    }

    #[test]
    fn an_excerpt_without_a_gap_matches_one_of_the_text_without_it() {
        // Short and long values, with the gap before, around and after the
        // window, and multi-byte characters at its edges.
        let long = format!(
            "{}{}{}",
            "\u{E9}".repeat(3000),
            "gap",
            "\u{E9}".repeat(3000)
        );
        for (text, gap) in [
            ("abcdef".to_owned(), 2..4),
            (long.clone(), 6000..6003),
            (long.clone(), 0..2),
            (long.clone(), 12001..12003),
        ] {
            let mut without = text.clone();
            without.replace_range(gap.clone(), "");

            for caret in [0, gap.start, without.len()] {
                assert_eq!(
                    ImeSurrounding::around_selection_without(&text, gap.clone(), caret, caret),
                    ImeSurrounding::around_selection(&without, caret, caret),
                    "gap {gap:?} caret {caret}"
                );
            }
        }
    }

    #[test]
    fn a_selection_beyond_the_limit_shares_nothing() {
        let text = "a".repeat(5000);
        let shared = ImeSurrounding::around_selection(&text, 0, 4500);
        assert_eq!(shared, ImeSurrounding::default());
    }
}
