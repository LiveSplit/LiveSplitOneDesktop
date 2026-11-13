//! Windows word-editing policy.

use crate::words::Policy;

/// Ctrl+Right moves to the next word's start, as in Windows edit controls and
/// Chromium's Windows editing behavior (`ShouldSkipSpaceWhenMovingRight`).
pub(crate) const POLICY: Policy = Policy {
    skip_spaces_forward: true,
    extend_across_anchor: true,
};
