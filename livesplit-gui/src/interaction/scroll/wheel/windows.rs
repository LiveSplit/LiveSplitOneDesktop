//! Discrete Windows wheel policy in logical coordinates. Native settings are read at input admission.

/// Whole wheel notches glide (see `scroll::Glide`).
pub(crate) const GLIDES: bool = true;

/// Logical pixels per wheel line: Chrome's Windows value, so one notch at the
/// default three lines moves 100 pixels like a browser page does. Chromium
/// converts Windows wheel lines with `kScrollbarPixelsPerLine = 100 / 3` in
/// ui/events/blink/web_input_event_builders_win.cc.
pub(crate) const LINE_DISTANCE: f32 = 100.0 / 3.0;
