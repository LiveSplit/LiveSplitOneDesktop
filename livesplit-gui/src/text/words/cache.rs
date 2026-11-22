//! The analysis of an editable text, reused while that text is unchanged.
//!
//! Callers ask with their current text; the cache owns a copy of the text it
//! analyzed and owns no field, revision or invalidation hook. A field's
//! revision also changes with every caret movement, which must not discard
//! the analysis, so the cache compares contents instead.

use crate::text::words::Words;

/// Starts out as the analysis of the empty text, which has no runs.
#[derive(Debug, Default)]
pub(crate) struct Cache {
    text: String,
    words: Words,
}

impl Cache {
    /// The analysis of `text`. Comparing the copy costs one pass over the text
    /// without allocating, which is far cheaper than segmenting it again; a
    /// changed text is analyzed again into the existing allocations.
    pub fn get(&mut self, text: &str) -> &Words {
        if self.text != text {
            self.text.clear();
            self.text.push_str(text);
            self.words.analyze(text);
        }

        &self.words
    }
}
