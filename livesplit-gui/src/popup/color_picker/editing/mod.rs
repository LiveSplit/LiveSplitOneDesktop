//! The picker popup's part of each editing engine: its channel fields'
//! context menu.
//!
//! With the `portable` engine a secondary press or the keyboard menu shortcut
//! on a channel field opens the custom text context menu as a nested popup,
//! and its result edits the focused field. With `native` editing the field's
//! view shows the platform's own text menu, so the popup only lets the press
//! focus the field and has no menu of its own. Both implement the same
//! methods on `ColorPickerPopup` and the same per-popup `State`.

#[cfg(native_text)]
mod native;
#[cfg(native_text)]
pub(crate) use native::State;
#[cfg(not(native_text))]
pub(crate) mod portable;
#[cfg(not(native_text))]
pub(crate) use portable::State;
