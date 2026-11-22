//! The model's editing state and operations, per editing engine.
//!
//! The portable engine edits the model itself: keyboard edits, caret
//! navigation, input-method composition shown in the field, and an undo
//! history of the model's own edits. A native text editor does all of that in
//! its view and commits values back, so its `Editing` holds nothing, its
//! programmatic edits keep no history and the model never sees a composition.
//!
//! Both engines provide the same hooks to the shared model: `Editing` (the
//! state slot, told when the selection moves or history breaks) and the
//! `TextInput` operations `replace_range`, `insert_text`, `display_text`,
//! `display_caret` and `has_active_preedit`.

#[cfg(native_text)]
mod native;
#[cfg(native_text)]
pub(crate) use native::Editing;
#[cfg(not(native_text))]
pub(crate) mod portable;
#[cfg(not(native_text))]
pub(crate) use portable::Editing;
