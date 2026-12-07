//! Scrolling and table viewports own their visible ranges and bounded input state.

pub(crate) mod keyboard;
pub(crate) mod panel;
pub(crate) mod scroll_state;
pub(crate) mod scrollbar;
pub(crate) mod table;
pub(crate) mod vertical;
pub(crate) mod wheel_gesture;

/// Whether to reveal the focused descendant after the child handles an event.
///
/// Like ordinary Chromium mouse focus, a click can change logical focus
/// while leaving the viewport where it is. Scrolling on press can move the
/// target before release, and scrolling on release can invalidate a popup's
/// anchor. Keyboard navigation and accessibility focus can reach controls
/// beyond the clip, so those paths still reveal focus.
///
/// This only decides whether the event queues a reveal. A reveal that is
/// already pending, for example from a focus change made through
/// `focus_last`, still runs on the next layout whatever the current event
/// chose.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum FocusReveal {
    /// Keep the scroll position for pointer input, frames and other passive
    /// events. A separate scroll request from the child still takes effect.
    Keep,
    /// Reveal focus after keyboard navigation within the child.
    Reveal,
}
