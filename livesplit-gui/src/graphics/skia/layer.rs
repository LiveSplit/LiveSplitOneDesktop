//! Immutable window-resolution pixels for restoring a previously drawn layer.
//! The caller owns the whole destination at device origin and tracks which rows
//! need replacing. Surfaces created by the canvas retain its native rasterizer.

use crate::graphics::{AutoCanvasRestore, Canvas, skia::canvas::from_skia_canvas};
use skia_safe as sk;
use std::ops::Range;

/// A snapshot of a window layer in physical pixels. GPU snapshots belong to one device.
pub struct CachedLayer(sk::Image);

impl CachedLayer {
    /// Paint once into a transparent, device-pixel canvas on the destination's
    /// backend. A GPU snapshot stays on that GPU.
    pub fn record(canvas: &Canvas, size: (i32, i32), draw: impl FnOnce(&Canvas)) -> Option<Self> {
        if size.0 <= 0 || size.1 <= 0 {
            return None;
        }
        let native = canvas.native();
        let info = native.image_info().with_dimensions(size);
        let mut surface = native.new_surface(&info, native.props().as_ref())?;
        surface.canvas().clear(sk::Color::TRANSPARENT);
        draw(from_skia_canvas(surface.canvas()));
        surface
            .image_snapshot_with_bounds(sk::IRect::from_size(size))
            .map(Self)
    }

    /// Replace complete physical rows, including fully transparent pixels.
    /// Rows are clipped to the layer. A changed GPU device requires a new layer.
    pub fn restore(&self, canvas: &Canvas, rows: Range<i32>) -> bool {
        let rows = rows.start.max(0)..rows.end.min(self.0.height());
        if rows.is_empty() {
            return true;
        }
        #[cfg(target_os = "windows")]
        {
            let context = canvas.native().recording_context();
            if self.0.is_texture_backed() != context.is_some()
                || context.is_some_and(|mut c| !self.0.is_valid(Some(c.as_recorder())))
            {
                return false;
            }
        }
        let canvas = AutoCanvasRestore::guard(canvas, true);
        canvas.reset_matrix();
        let native = canvas.native();
        native.clip_rect(
            sk::Rect::new(
                0.0,
                rows.start as f32,
                self.0.width() as f32,
                rows.end as f32,
            ),
            None,
            false,
        );
        let mut paint = sk::Paint::default();
        paint.set_blend_mode(sk::BlendMode::Src);
        native.draw_image(&self.0, (0.0, 0.0), Some(&paint));
        true
    }
}
