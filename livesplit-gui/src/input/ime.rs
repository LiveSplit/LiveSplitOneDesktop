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
    /// composition itself in place.
    DeleteSurrounding {
        before_bytes: usize,
        after_bytes: usize,
    },
    /// The input method became inactive; any composition is gone.
    Disabled,
}

bitflags::bitflags! {
    /// What the focused text input tells the input method about its content.
    /// Backends pass these hints along with the caret area; they never send
    /// surrounding text.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
    pub struct ImeHint: u8 {
        /// No special handling.
        const NONE = 0;
        /// The content is private, such as a password or token: the input
        /// method must not learn from it, suggest it or keep it in history.
        const SENSITIVE_DATA = 1 << 0;
    }
}
