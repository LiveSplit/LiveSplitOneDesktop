//! Pointer buttons and scrolling as widgets receive them.
//!
//! Backends translate native button and wheel events into these types. The
//! scroll source is part of the event because only the backend can tell a
//! wheel from a touchpad; widgets and the wheel policy decide what to do with
//! that knowledge (for example, whether a delta glides).

use dpi::PhysicalPosition;

/// A mouse button. Buttons beyond the five common ones are numbered by the
/// backend, starting after Forward; nothing in the GUI distinguishes them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
    Back,
    Forward,
    Other(u16),
}

/// How far a scroll event moves. In both units, positive values move the
/// content right and down, revealing more of it to the left and above.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MouseScrollDelta {
    /// Both pairs are (horizontal, vertical). Continuous scroll areas use
    /// `lines` (characters on the horizontal axis). Discrete controls use
    /// `steps`, in wheel notches where the backend knows the rotation.
    /// Keeping both preserves fractional notches even when the user's scroll
    /// preference maps one notch to several lines. A disabled axis is zero
    /// in both pairs.
    LineDelta {
        lines: (f32, f32),
        steps: (f64, f64),
    },
    /// Pixels, as touchpads and some high resolution wheels report them.
    /// Backends report physical pixels; the runner converts them to logical
    /// window units before widgets receive them.
    PixelDelta(PhysicalPosition<f64>),
}

impl MouseScrollDelta {
    /// A wheel that reports one line per notch, including fractional notches.
    pub const fn wheel_steps(x: f32, y: f32) -> Self {
        Self::LineDelta {
            lines: (x, y),
            steps: (x as f64, y as f64),
        }
    }
}

/// The progress of a continuous gesture, such as a touchpad scroll.
///
/// Discrete wheel events report `Moved` alone. Gestures report `Started`,
/// any number of `Moved` (including the touchpad's own inertia) and then
/// `Ended`, or `Cancelled` when the system takes the gesture away.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TouchPhase {
    Started,
    Moved,
    Ended,
    Cancelled,
}

/// The kind of device a scroll event came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ScrollSource {
    /// A mouse wheel, notched or high resolution.
    Wheel,
    /// A touchpad or another device that already scrolls smoothly, including
    /// its own inertia. Its deltas must never be smoothed a second time.
    Touchpad,
    /// The backend cannot tell. winit reports no device kind, so its events
    /// are all of this kind, and consumers fall back to judging the delta.
    Unknown,
}
