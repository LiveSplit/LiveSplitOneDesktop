//! Existing Windows/Linux response order; native window behavior stays elsewhere.
//!
//! Callers supply already-localized actions and retain their declared identities.

use crate::platform::dialog::ButtonOrder;

pub const BUTTON_ORDER: ButtonOrder = ButtonOrder::Declared;
