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
}

impl FrameRequest {
    pub const fn animation() -> Self {
        Self {
            animation: true,
            deadline: None,
        }
    }

    pub const fn deadline(deadline: Option<Instant>) -> Self {
        Self {
            animation: false,
            deadline,
        }
    }

    pub fn merge(self, other: Self) -> Self {
        Self {
            animation: self.animation || other.animation,
            deadline: match (self.deadline, other.deadline) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (a, b) => a.or(b),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::frame::*;
    use std::time::Duration;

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
