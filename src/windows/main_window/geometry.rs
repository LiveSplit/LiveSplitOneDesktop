//! Owns existing border hit testing and main-window sizing calculations.
//! Native event callbacks and file operations remain with sibling implementations.
//! Callers use logical sizes with the supplied window scale, and preserve the
//! distinction between programmatic/passive synchronization and user resizing;
//! layout recommendations consume the existing timer/layout state without extra work.

use crate::{
    platform::capabilities::supports_drag_resize_window,
    skia_renderer::recommended_layout_resolution, windows::main_window::MainWindow,
};
use livesplit_core::layout::Layout;
use livesplit_gui::{
    skia_safe::Point,
    winit::{
        dpi::LogicalSize,
        window::{ResizeDirection, Window},
    },
};

const RESIZE_BORDER_THICKNESS: f32 = 6.0;

impl MainWindow {
    pub fn set_programmatic_window_size(&mut self, size: LogicalSize<f64>) {
        self.pending_programmatic_resize = Some(size);
        // Programmatic size synchronization already publishes its own window update.
        let _ = self.shared_layout.sync_window_size(size);
    }

    pub fn sizes_match_within_physical_pixel(
        left: LogicalSize<f64>,
        right: LogicalSize<f64>,
        scale_factor: f64,
    ) -> bool {
        let tolerance = if scale_factor.is_finite() && scale_factor > 0.0 {
            1.0 / scale_factor
        } else {
            0.0
        };

        (left.width - right.width).abs() <= tolerance
            && (left.height - right.height).abs() <= tolerance
    }

    pub fn resize_direction_for(
        &self,
        window: &dyn Window,
        position: Point,
    ) -> Option<ResizeDirection> {
        if !supports_drag_resize_window() {
            return None;
        }

        let scale_factor = window.scale_factor() as f32;
        let size = window.surface_size();
        let width = size.width as f32 / scale_factor;
        let height = size.height as f32 / scale_factor;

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

    pub fn recommended_window_size_for_layout(&mut self, layout: &mut Layout) -> LogicalSize<f64> {
        let current_window_size = self.shared_layout.window_size();
        let lang = self
            .config
            .read(|config| Self::configured_language(config, &self.automatic_language));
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
