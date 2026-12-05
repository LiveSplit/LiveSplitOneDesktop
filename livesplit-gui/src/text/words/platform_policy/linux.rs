//! Word-editing policy of Linux and every other target without its own.

use crate::text::words::Policy;

/// Blink’s Unix editing behavior moves forward to the end of the word. A
/// following space belongs to the next movement. Ctrl+Shift+Arrow can extend
/// a selection across its original anchor.
pub(crate) const POLICY: Policy = Policy {
    skip_spaces_forward: false,
    select_trailing_spaces: false,
    extend_across_anchor: true,
};
