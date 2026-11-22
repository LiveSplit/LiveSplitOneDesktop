//! Windows word-editing policy.

use crate::text::words::Policy;

/// Ctrl+Right moves to the next word's start and double-click selects a word
/// with the spaces after it, as in Windows edit controls and Chromium's Windows
/// editing behavior (`ShouldSkipSpaceWhenMovingRight`, and the
/// `SelectTrailingWhitespaceEnabled` setting, which is on only for Windows).
pub(crate) const POLICY: Policy = Policy {
    skip_spaces_forward: true,
    select_trailing_spaces: true,
    extend_across_anchor: true,
};
