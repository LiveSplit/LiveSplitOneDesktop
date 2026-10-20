//! Command-modifier and context-menu bindings selected independently of widgets.
//!
//! Callers supply winit modifier state; widgets retain shortcut/selection routing.
//! This module owns no input state, native events, window or accessibility focus.

#[cfg(any(not(target_os = "macos"), test))]
mod control;
#[cfg(any(all(not(target_os = "windows"), not(target_os = "macos")), test))]
mod linux;
#[cfg(any(target_os = "macos", test))]
mod macos;
#[cfg(any(target_os = "windows", test))]
mod windows;

#[cfg(test)]
mod tests;

// Shortcut handling and additive-selection gestures should follow the
// platform's primary command key instead of sprinkling ad hoc
// Ctrl-or-Super checks throughout the codebase. macOS conventionally uses
// Command for these interactions, while Windows and Linux use Control.
// Centralizing that policy keeps the app's editing behavior consistent.
#[cfg(not(target_os = "macos"))]
pub use control::command_modifier_active;
#[cfg(target_os = "macos")]
pub use macos::command_modifier_active;

#[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
pub(crate) use linux::context_menu_requested;
#[cfg(target_os = "macos")]
pub(crate) use macos::context_menu_requested;
#[cfg(target_os = "windows")]
pub(crate) use windows::context_menu_requested;
