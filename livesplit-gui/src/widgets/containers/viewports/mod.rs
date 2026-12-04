//! Scrolling and table viewports own their visible ranges and bounded input state.

pub(crate) mod keyboard;
pub(crate) mod panel;
pub(crate) mod scroll_state;
pub(crate) mod scrollbar;
pub(crate) mod table;
pub(crate) mod vertical;
pub(crate) mod wheel_gesture;

/// Whether an event the viewport routed to its child requests that the
/// focused descendant be scrolled into view once the child has handled it.
///
/// This only decides whether the event queues a reveal. A reveal that is
/// already pending, for example from a focus change made through
/// `focus_last`, still runs on the next layout whatever the current event
/// chose.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum FocusReveal {
    /// Queue no reveal for this event. Hovering, wheel turns and frames
    /// cannot move focus, and revealing the focused descendant after them
    /// would undo the user's own scrolling.
    Keep,
    /// Queue a reveal of the focused area: clicks, Tab and similar input can
    /// move focus to a descendant that is currently scrolled out of view.
    Reveal,
}
