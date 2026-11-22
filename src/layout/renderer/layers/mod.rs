//! Retains the timer's static scene in device pixels. The damage tracker owns
//! buffer history; this module restores each region and composites live ink.
//! The caller owns the whole window at device origin with a uniform scale.

#[cfg(test)]
mod tests;

use crate::layout::renderer::{
    TimerScene,
    damage::{History, Policy, Viewport},
    scene::{render_background, render_layer},
};
use livesplit_gui::graphics::{BACKEND, CachedLayer, Canvas, Color, Image, WindowFrame};

#[derive(Default)]
pub struct Layers {
    target: Option<(Viewport, Policy)>,
    bottom: Option<CachedLayer>,
    history: History,
}

impl Layers {
    /// Paint the current scene into this specific buffer. Its age is relative
    /// to presented frames; a failed draw or new presenter supplies age zero.
    pub fn paint(
        &mut self,
        frame: WindowFrame<'_>,
        logical: [f32; 2],
        scene: &TimerScene,
        blurred: &mut Option<(u64, Image)>,
    ) {
        let (canvas, age) = frame.into_parts();
        let viewport = Viewport::new(logical, canvas.device_scale().unwrap_or(1.0));
        let policy = Policy::for_target(BACKEND, canvas.is_gpu_backed());
        let changed = scene.bottom_layer_changed() || self.target != Some((viewport, policy));
        if changed {
            self.target = Some((viewport, policy));
            self.bottom = None;
            self.history.reset(policy);
        }

        let top = scene.top_layer();
        let damage = self.history.update(top, viewport, age);
        let regions = damage.as_slice();
        if !changed {
            if regions.is_empty() {
                return;
            }
            // One-shot frames (particularly during resize) don't need a bitmap.
            // Record the base on the second frame that actually needs its pixels.
            if self.bottom.is_none() {
                self.bottom = CachedLayer::record(
                    canvas,
                    (viewport.pixels.width(), viewport.pixels.height()),
                    |layer| {
                        layer.scale((viewport.scale, viewport.scale));
                        paint_bottom(layer, scene, blurred);
                    },
                );
            }
            if let Some(base) = &self.bottom
                && regions.iter().all(|&rect| base.restore_rect(canvas, rect))
            {
                // Regions may overlap. Finish every replacement first, then
                // blend each affected item exactly once, in scene order.
                if let Some(items) = self.history.items()
                    && regions != [viewport.pixels]
                {
                    render_layer(
                        canvas,
                        top.iter().zip(items).filter_map(|(entity, ink)| {
                            damage.touches(ink.bounds).then_some(entity)
                        }),
                    );
                } else {
                    render_layer(canvas, top);
                }
                return;
            }
        }

        // Recover even if some rectangles were already restored before a native
        // copy failed. Retry the cache on the current device next frame.
        self.bottom = None;
        canvas.clear(Color::TRANSPARENT);
        paint_bottom(canvas, scene, blurred);
        render_layer(canvas, top);
    }
}

fn paint_bottom(canvas: &Canvas, scene: &TimerScene, blurred: &mut Option<(u64, Image)>) {
    render_background(canvas, scene, blurred);
    render_layer(canvas, scene.bottom_layer());
}
