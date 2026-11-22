//! Windows editing conventions for the common named-key translator.

use crate::text::editing::bindings::common as editing;

// Windows edit controls and Chromium on Windows undo with Alt+Backspace.
// https://chromium.googlesource.com/chromium/src/+/refs/heads/main/third_party/blink/renderer/core/editing/editing_behavior.cc
pub(crate) const EDITING_POLICY: editing::Policy = editing::Policy {
    alt_backspace_undoes: true,
    ctrl_shift_backspace_kills_line: false,
};
