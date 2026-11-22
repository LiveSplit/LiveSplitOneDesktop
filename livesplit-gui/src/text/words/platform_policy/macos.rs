//! macOS word-editing policy for text the GUI edits itself.
//!
//! Editable fields are native AppKit views with their own word handling; this
//! policy serves custom text such as selectable Markdown.

use crate::text::words::Policy;

/// Option+Right moves to the end of a word. Extending a selection by words
/// stops at the anchor before crossing it, as in Chromium's Mac editing
/// behavior (`ShouldExtendSelectionByWordOrLineAcrossCaret`).
pub(crate) const POLICY: Policy = Policy {
    skip_spaces_forward: false,
    select_trailing_spaces: false,
    extend_across_anchor: false,
};
