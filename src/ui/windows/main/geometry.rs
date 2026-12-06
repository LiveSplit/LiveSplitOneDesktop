//! Owns border hit testing and the main window's programmatic size requests.
//! Native event callbacks and file operations remain with sibling implementations,
//! and the timer view computes layout size recommendations. Callers use logical
//! sizes with the supplied window scale, and preserve the distinction between
//! programmatic/passive synchronization and user resizing.

use crate::{
    layout::shared::sizes_match_within_physical_pixel,
    platform::capabilities::supports_drag_resize_window, ui::windows::main::MainWindow,
};
use livesplit_core::layout::Layout;
use livesplit_gui::{ResizeDirection, Window, dpi::LogicalSize, graphics::Point};

const RESIZE_BORDER_THICKNESS: f32 = 6.0;

/// The pointer while it is over the timer. Leaving the window forgets the
/// position and the border together, so a resize cursor cannot outlive the
/// position that produced it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pointer {
    /// In logical coordinates of the timer's surface.
    pub position: Point,
    /// The border a press at `position` resizes from, if any.
    pub resize_direction: Option<ResizeDirection>,
}

impl Pointer {
    pub fn over(window: &Window, position: Point) -> Self {
        let resize_direction = supports_drag_resize_window()
            .then(|| {
                let scale_factor = window.scale_factor() as f32;
                let size = window.surface_size();
                resize_direction_at(
                    position,
                    size.width as f32 / scale_factor,
                    size.height as f32 / scale_factor,
                )
            })
            .flatten();

        Self {
            position,
            resize_direction,
        }
    }
}

/// Which of the window system's size reports the timer caused itself.
///
/// A report the timer caused only synchronizes the layout's window size; any
/// other is the user resizing the timer, which modifies the layout. The
/// window system reports every size change, including the first placement,
/// DPI handoffs and the sizes the timer asks for, and nothing else tells those
/// apart from a user's drag.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SizeSync {
    /// No size has been reported yet. The first report is the window's
    /// initial placement, whatever size it has.
    Initial,
    /// The timer asked for this size, and its report has not arrived yet.
    Programmatic(LogicalSize<f64>),
    /// Every report the timer expects has arrived.
    Settled,
}

impl SizeSync {
    /// Record that the timer asked the window system for `size`.
    pub fn expect(&mut self, size: LogicalSize<f64>) {
        // The initial placement already accepts any size, and it ends with the
        // first report either way, so a request cannot change what it accepts.
        if *self != Self::Initial {
            *self = Self::Programmatic(size);
        }
    }

    /// Classify a reported `size`, returning whether the timer caused it.
    /// A report that misses the requested size is the user's, and the
    /// request stays expected: its own report may still arrive.
    pub fn resized(&mut self, size: LogicalSize<f64>, scale_factor: f64) -> bool {
        let caused = match *self {
            Self::Initial => true,
            Self::Programmatic(expected) => {
                sizes_match_within_physical_pixel(expected, size, scale_factor)
            }
            Self::Settled => false,
        };

        if caused {
            *self = Self::Settled;
        }

        caused
    }

    /// A DPI handoff is always synchronized passively. It drops a pending
    /// request, but leaves the initial placement still to come.
    pub fn scale_factor_changed(&mut self) {
        if let Self::Programmatic(_) = self {
            *self = Self::Settled;
        }
    }
}

/// Classify `position` against the borders of a `width` by `height` logical
/// surface.
fn resize_direction_at(position: Point, width: f32, height: f32) -> Option<ResizeDirection> {
    let left = position.x <= RESIZE_BORDER_THICKNESS;
    let right = position.x >= (width - RESIZE_BORDER_THICKNESS);
    let top = position.y <= RESIZE_BORDER_THICKNESS;
    let bottom = position.y >= (height - RESIZE_BORDER_THICKNESS);

    match (left, right, top, bottom) {
        (true, false, true, false) => Some(ResizeDirection::NorthWest),
        (false, true, true, false) => Some(ResizeDirection::NorthEast),
        (true, false, false, true) => Some(ResizeDirection::SouthWest),
        (false, true, false, true) => Some(ResizeDirection::SouthEast),
        (false, false, true, false) => Some(ResizeDirection::North),
        (false, false, false, true) => Some(ResizeDirection::South),
        (true, false, false, false) => Some(ResizeDirection::West),
        (false, true, false, false) => Some(ResizeDirection::East),
        _ => None,
    }
}

impl MainWindow {
    pub fn set_programmatic_window_size(&mut self, size: LogicalSize<f64>) {
        self.size_sync.expect(size);
        // Programmatic size synchronization already publishes its own window update.
        let _ = self.shared_layout.sync_window_size(size);
    }

    pub fn recommended_window_size_for_layout(&mut self, layout: &mut Layout) -> LogicalSize<f64> {
        let lang = self
            .config
            .read(|config| Self::configured_language(config, &self.languages.automatic));
        self.view
            .recommended_size(&self.shared_layout, layout, &self.timer, lang)
    }
}

#[cfg(test)]
mod tests {
    //! Border classification on plain logical sizes, without a native window.

    use crate::ui::windows::main::geometry::*;

    #[test]
    fn borders_resize_and_the_interior_drags() {
        let (width, height) = (300.0, 200.0);
        let inside = RESIZE_BORDER_THICKNESS;
        let outside = RESIZE_BORDER_THICKNESS + 1.0;

        for (x, y, expected) in [
            (inside, inside, Some(ResizeDirection::NorthWest)),
            (width - inside, inside, Some(ResizeDirection::NorthEast)),
            (inside, height - inside, Some(ResizeDirection::SouthWest)),
            (
                width - inside,
                height - inside,
                Some(ResizeDirection::SouthEast),
            ),
            (width / 2.0, inside, Some(ResizeDirection::North)),
            (width / 2.0, height - inside, Some(ResizeDirection::South)),
            (inside, height / 2.0, Some(ResizeDirection::West)),
            (width - inside, height / 2.0, Some(ResizeDirection::East)),
            (outside, outside, None),
            (width / 2.0, height / 2.0, None),
            (width - outside, height - outside, None),
        ] {
            assert_eq!(
                resize_direction_at(Point::new(x, y), width, height),
                expected,
                "at ({x}, {y})"
            );
        }
    }

    #[test]
    fn size_reports_the_timer_caused_synchronize_and_others_are_user_resizes() {
        const SCALE: f64 = 2.0;
        let requested = LogicalSize::new(300.0, 500.0);
        // Within half a logical pixel, which is one physical pixel at `SCALE`.
        let rounded = LogicalSize::new(300.5, 499.5);
        let other = LogicalSize::new(320.0, 500.0);
        let pending = SizeSync::Programmatic(requested);

        // (state, request, report, caused by the timer, state afterwards)
        for (before, request, report, caused, after) in [
            (SizeSync::Initial, None, other, true, SizeSync::Settled),
            (
                SizeSync::Initial,
                Some(requested),
                other,
                true,
                SizeSync::Settled,
            ),
            (pending, None, rounded, true, SizeSync::Settled),
            (pending, None, other, false, pending),
            (pending, Some(other), other, true, SizeSync::Settled),
            (SizeSync::Settled, None, other, false, SizeSync::Settled),
            (
                SizeSync::Settled,
                Some(requested),
                requested,
                true,
                SizeSync::Settled,
            ),
        ] {
            let mut sync = before;
            if let Some(size) = request {
                sync.expect(size);
            }

            assert_eq!(
                sync.resized(report, SCALE),
                caused,
                "{before:?} with {request:?} reports {report:?}"
            );
            assert_eq!(
                sync, after,
                "{before:?} with {request:?} reports {report:?}"
            );
        }
    }

    #[test]
    fn a_late_report_of_the_requested_size_still_synchronizes() {
        let requested = LogicalSize::new(300.0, 500.0);
        let mut sync = SizeSync::Settled;
        sync.expect(requested);

        assert!(!sync.resized(LogicalSize::new(320.0, 500.0), 1.0));
        assert!(sync.resized(requested, 1.0));
        assert_eq!(sync, SizeSync::Settled);
    }

    #[test]
    fn a_scale_change_settles_a_request_but_not_the_initial_placement() {
        let mut sync = SizeSync::Initial;
        sync.scale_factor_changed();
        assert_eq!(sync, SizeSync::Initial);

        let mut sync = SizeSync::Settled;
        sync.expect(LogicalSize::new(300.0, 500.0));
        sync.scale_factor_changed();
        assert_eq!(sync, SizeSync::Settled);
        sync.scale_factor_changed();
        assert_eq!(sync, SizeSync::Settled);
    }

    #[test]
    fn a_surface_too_small_for_two_borders_has_no_resize_direction() {
        // Both opposite borders claim every position, which no direction
        // describes. Dragging moves the window instead.
        let size = RESIZE_BORDER_THICKNESS;
        assert_eq!(
            resize_direction_at(Point::new(size / 2.0, size / 2.0), size, size),
            None
        );
    }
}
