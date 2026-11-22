//! Word-editing policy of Linux and every other target without its own.

use crate::text::words::Policy;

/// GTK, Qt and Chromium's Unix editing behavior move forward to the end of a
/// word and let Ctrl+Shift+Arrow extend a selection across its anchor.
pub(crate) const POLICY: Policy = Policy {
    skip_spaces_forward: false,
    select_trailing_spaces: false,
    extend_across_anchor: true,
};
