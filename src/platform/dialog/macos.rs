//! macOS trailing-default dialog order, with Cancel immediately before it.
//!
//! This pure policy owns no AppKit resources and changes no response semantics.
//! Secondary actions retain their relative order before the dismissal pair.

use crate::platform::dialog::ButtonOrder;

// Horizontal dialog rows place the default action at the trailing edge. Keep
// this separate from focus traversal and from document commit/discard policy.
// https://developer.apple.com/design/human-interface-guidelines/alerts
pub const BUTTON_ORDER: ButtonOrder = ButtonOrder::DefaultLast;
