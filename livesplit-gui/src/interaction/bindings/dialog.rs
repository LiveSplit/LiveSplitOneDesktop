//! Dialog-key routing below application responses and retained widget focus.
//!
//! Backends classify a press; callers retain modifier state, enforce opening
//! guards and execute their own default/cancel commands. Ordinary widget input
//! and deliberately ignored activation combinations are distinct outcomes.

/// Where a dialog sends a key press before its focused widget can activate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DialogKeyAction {
    /// Invoke the configured default; without one, leave the key to the widget.
    Default,
    /// Invoke the configured cancel action; without one, leave it to the widget.
    Cancel,
    /// Dispatch ordinary input, including Space, to the focused widget.
    Widget,
    /// Do not let an unsupported modified activation key reach a button.
    Ignore,
}
