//! How the channel fields interpret their input, per editing engine.
//!
//! Matches the text-input widget's split (see `widgets::text_input`): the
//! `portable` engine hit-tests presses and drags, edits through keys, IME
//! events and commands, and backs the custom context menu; with `native`
//! editing, presses only move focus and commands only traverse it. Both
//! implement the same methods on `ColorPickerInputs`.

#[cfg(not(native_text))]
mod portable;
