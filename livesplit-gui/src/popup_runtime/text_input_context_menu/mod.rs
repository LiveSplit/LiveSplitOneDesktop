//! The custom context menu of text fields, per editing engine.
//!
//! Only the `portable` engine opens this menu (see `text_input::controller`).
//! Where a native text editor owns every field, its views show the platform's
//! own text menu instead, so `native` replaces the menu with a type that has
//! no values: the popup window can still name the kind, but no code can open,
//! paint or route input to one, and none of the menu's code is compiled.

#[cfg(native_text)]
mod native;
#[cfg(native_text)]
pub(crate) use native::TextInputContextMenuPopup;
#[cfg(not(native_text))]
mod portable;
#[cfg(not(native_text))]
pub(crate) use portable::{TextInputContextMenuPopup, TextInputContextMenuPopupRequest};
