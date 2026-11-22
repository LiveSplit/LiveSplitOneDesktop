//! Work and deadlines requested by a window’s content. The presenter schedules
//! frames. Callers merge requests so a later animation cannot discard a timer.

use std::time::Instant;

/// Work requested by a widget tree, independent of a display's refresh rate.
///
/// Animation and deadlines are separate: merging an animated toggle with an
/// auto-splitter poll must not lose that poll when animation is suspended (for
/// example while the window is minimized). Only the presenter chooses when an
/// animation frame can be drawn; widgets never manufacture a 16 ms deadline.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FrameRequest {
    pub animation: bool,
    pub deadline: Option<Instant>,
    native_mount: bool,
}

impl FrameRequest {
    pub const fn new(animation: bool, deadline: Option<Instant>) -> Self {
        Self {
            animation,
            deadline,
            native_mount: false,
        }
    }

    pub const fn animation() -> Self {
        Self::new(true, None)
    }

    pub const fn deadline(deadline: Option<Instant>) -> Self {
        Self::new(false, deadline)
    }

    pub(crate) const fn native_mount() -> Self {
        Self {
            animation: false,
            deadline: None,
            native_mount: true,
        }
    }

    pub(crate) const fn needs_frame(self) -> bool {
        self.animation || self.native_mount
    }

    pub fn merge(self, other: Self) -> Self {
        Self {
            animation: self.animation || other.animation,
            native_mount: self.native_mount || other.native_mount,
            deadline: match (self.deadline, other.deadline) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (a, b) => a.or(b),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::host::frame::*;
    use std::time::Duration;

    #[test]
    fn native_mount_requests_one_frame_without_changing_animation_policy() {
        let now = Instant::now();
        let request = FrameRequest::native_mount().merge(FrameRequest::deadline(Some(now)));

        assert!(request.needs_frame());
        assert!(!request.animation);
        assert_eq!(request.deadline, Some(now));
    }

    #[test]
    fn merging_animation_preserves_independent_deadlines() {
        let now = Instant::now();
        let request = FrameRequest::animation()
            .merge(FrameRequest::deadline(Some(
                now + Duration::from_millis(100),
            )))
            .merge(FrameRequest::deadline(Some(now)));
        assert!(request.animation);
        assert_eq!(request.deadline, Some(now));
        assert_eq!(request.merge(FrameRequest::default()), request);
    }
}
