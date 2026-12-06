//! Owns existing border hit testing and main-window sizing calculations.
//! Native event callbacks and file operations remain with sibling implementations.
//! Callers use logical sizes with the supplied window scale, and preserve the
//! distinction between programmatic/passive synchronization and user resizing;
//! layout recommendations consume the existing timer/layout state without extra work.

use crate::{
    layout::renderer::recommended_layout_resolution,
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
        self.pending_programmatic_resize = Some(size);
        // Programmatic size synchronization already publishes its own window update.
        let _ = self.shared_layout.sync_window_size(size);
    }

    pub fn recommended_window_size_for_layout(&mut self, layout: &mut Layout) -> LogicalSize<f64> {
        let current_window_size = self.shared_layout.window_size();
        let lang = self
            .config
            .read(|config| Self::configured_language(config, &self.languages.automatic));
        let timer = self
            .timer
            .read()
            .expect("timer lock should not be poisoned");
        let snapshot = timer.snapshot();

        self.shared_layout.update_state(
            &mut self.layout_state,
            &mut self.image_cache,
            &snapshot,
            lang,
        );

        let next_state = layout.state(&mut self.image_cache, &snapshot, lang);

        self.fonts
            .as_ref()
            .and_then(|fonts| {
                recommended_layout_resolution(
                    fonts,
                    &self.layout_state,
                    [
                        current_window_size.width as f32,
                        current_window_size.height as f32,
                    ],
                    &next_state,
                    &self.image_cache,
                )
            })
            .map(|[width, height]| LogicalSize::new(width.max(1.0) as f64, height.max(1.0) as f64))
            .unwrap_or(current_window_size)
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
