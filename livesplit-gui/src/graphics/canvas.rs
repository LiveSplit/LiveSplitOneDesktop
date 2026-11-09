//! The drawing canvas and a guard that restores its saved state.
//!
//! The canvas itself is a backend resource; the guard is backend-independent
//! because it only uses the canvas's save stack.

use std::ops::Deref;

pub use crate::graphics::backend::Canvas;

/// Constructs [`AutoRestoredCanvas`] guards.
pub struct AutoCanvasRestore;

impl AutoCanvasRestore {
    /// Remember the canvas's save depth (and push a save when `do_save`), so
    /// the returned guard restores the transform and clip when dropped, even
    /// on early returns.
    pub fn guard(canvas: &Canvas, do_save: bool) -> AutoRestoredCanvas<'_> {
        let save_count = canvas.save_count();
        if do_save {
            canvas.save();
        }

        AutoRestoredCanvas { canvas, save_count }
    }
}

/// Restores its canvas to the save depth it was created at when dropped.
/// Dereferences to the canvas for drawing in between.
pub struct AutoRestoredCanvas<'a> {
    canvas: &'a Canvas,
    save_count: usize,
}

impl Deref for AutoRestoredCanvas<'_> {
    type Target = Canvas;

    fn deref(&self) -> &Canvas {
        self.canvas
    }
}

impl Drop for AutoRestoredCanvas<'_> {
    fn drop(&mut self) {
        self.canvas.restore_to_count(self.save_count);
    }
}

#[cfg(test)]
mod tests {
    use crate::graphics::{AutoCanvasRestore, Rect, surfaces};

    #[test]
    fn guards_restore_the_clip_and_transform_they_found() {
        let mut surface = surfaces::raster_n32_premul((8, 8)).unwrap();
        let canvas = surface.canvas();
        let before = canvas.save_count();
        let bounds = canvas.local_clip_bounds();
        {
            let guard = AutoCanvasRestore::guard(canvas, true);
            guard.clip_rect(Rect::from_wh(2.0, 2.0), false);
            guard.translate((1.0, 1.0));
            assert_eq!(guard.save_count(), before + 1);
        }
        assert_eq!(canvas.save_count(), before);
        assert_eq!(canvas.local_clip_bounds(), bounds);
    }
}
