//! Linux editing conventions for the common named-key translator.

use crate::text::editing::bindings::common as editing;

// GTK and Chromium on Linux delete to the line's start with Ctrl+Shift+Backspace.
// https://chromium.googlesource.com/chromium/src/+/refs/heads/main/third_party/blink/renderer/core/editing/editing_behavior.cc
pub(crate) const EDITING_POLICY: editing::Policy = editing::Policy {
    alt_backspace_undoes: false,
    ctrl_shift_backspace_kills_line: true,
};
