//! How the text-input widget interprets input for its text, per editing engine.
//!
//! The widget's shared input dispatch owns its chrome (spin and suggestion
//! buttons, the secret eye), suggestions, focus traversal and popups. What a
//! press, a drag, a key, an IME event or an edit command does to the text
//! belongs to the controller's engine (see `text_input::controller`), and the
//! widget-side part of each engine lives here:
//!
//! - `portable`: hit testing and selection through the controller, raw key
//!   and IME editing, and the custom context menu.
//! - `native`: the platform's text view interprets all of that, so presses
//!   only move focus and commands only traverse focus. The custom context
//!   menu is not compiled, so no field can open it.
//!
//! Both modules implement the same methods on the widget (`interpret_*`,
//! `apply_text_command`, `open_keyboard_context_menu`, `apply_editing_result`
//! and `share_kill_buffer`) and the same per-widget `State`.

#[cfg(native_text)]
mod native;
#[cfg(native_text)]
pub(crate) use native::State;
#[cfg(not(native_text))]
mod portable;
#[cfg(not(native_text))]
pub(crate) use portable::State;
