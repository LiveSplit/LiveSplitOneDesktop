//! Retains the static scene in device pixels and tracks top-layer ink in each
//! recently presented frame. The caller owns an entire uniformly scaled window.
//! Presentation supplies buffer age; native backends own the cached pixels.

use crate::scene_renderer::{
    RendererImage, RendererLabel, RendererPath,
    scene::{SHADOW_OFFSET, render_background, render_layer},
};
use livesplit_core::rendering::{Entity, Scene, Transform};
use livesplit_gui::graphics::{CachedLayer, Canvas, Color, Image, Paint, WindowFrame};
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    ops::Range,
};

type TimerScene = Scene<RendererPath, RendererImage, RendererLabel>;

/// Scene-local cache for one timer window. Frame history belongs to its presenter.
#[derive(Default)]
pub struct Layers {
    geometry: Option<Geometry>,
    bottom: Option<CachedLayer>,
    // Age one is a persistent bitmap, age two a double buffer. Older buffers
    // still reuse the bottom bitmap; they just need all of its rows restored.
    history: [Option<TopFrame>; 2],
}

#[derive(Clone)]
struct TopFrame {
    rows: Range<i32>,
    hash: u64,
}

#[derive(Copy, Clone, PartialEq)]
struct Geometry {
    pixels: (i32, i32),
    logical: [f32; 2],
    scale: f32,
}

impl Layers {
    /// Paint the entire logical scene into the frame, preserving valid rows at its DPI.
    pub fn paint(
        &mut self,
        frame: WindowFrame<'_>,
        logical: [f32; 2],
        scene: &TimerScene,
        blurred: &mut Option<(u64, Image)>,
    ) {
        let (canvas, age) = frame.into_parts();
        let scale = canvas.device_scale().unwrap_or(1.0);
        let geometry = Geometry {
            pixels: (
                (logical[0] * scale).round() as i32,
                (logical[1] * scale).round() as i32,
            ),
            logical,
            scale,
        };
        let changed = scene.bottom_layer_changed() || self.geometry != Some(geometry);
        if changed {
            self.geometry = Some(geometry);
            self.bottom = None;
            self.history.fill(None);
        }

        let mut hasher = DefaultHasher::new();
        scene.top_layer().hash(&mut hasher);
        let hash = hasher.finish();
        let previous = age
            .checked_sub(1)
            .and_then(|i| self.history.get(usize::from(i)))
            .and_then(Option::as_ref);
        // Some refreshes show the same formatted time. Core hashes label
        // revisions, paints, transforms and shadow, including draw order.
        let current = if let Some(previous) = previous.filter(|old| old.hash == hash) {
            previous.clone()
        } else {
            let current = TopFrame {
                rows: top_rows(scene, geometry),
                hash,
            };
            let rows = previous.map_or(0..geometry.pixels.1, |old| {
                union(old.rows.clone(), current.rows.clone())
            });
            let restored = if changed {
                // One-shot frames (particularly during resize) do not warrant
                // allocating or copying a full-size bitmap. Record it only on
                // the second frame that actually needs this base.
                false
            } else if rows.is_empty() {
                true
            } else {
                if self.bottom.is_none() {
                    self.bottom = CachedLayer::record(canvas, geometry.pixels, |layer| {
                        layer.scale((scale, scale));
                        paint_bottom(layer, scene, blurred);
                    });
                }
                self.bottom
                    .as_ref()
                    .is_some_and(|layer| layer.restore(canvas, rows))
            };
            if !restored {
                // Incompatible devices and allocation failures can always be
                // drawn directly. Retry on the current backend next frame.
                self.bottom = None;
                canvas.clear(Color::TRANSPARENT);
                paint_bottom(canvas, scene, blurred);
            }
            render_layer(canvas, scene.top_layer());
            current
        };
        self.history.rotate_right(1);
        self.history[0] = Some(current);
    }
}

fn paint_bottom(canvas: &Canvas, scene: &TimerScene, blurred: &mut Option<(u64, Image)>) {
    render_background(canvas, scene, blurred);
    render_layer(canvas, scene.bottom_layer());
}

fn union(a: Range<i32>, b: Range<i32>) -> Range<i32> {
    if a.is_empty() {
        b
    } else if b.is_empty() {
        a
    } else {
        a.start.min(b.start)..a.end.max(b.end)
    }
}

fn top_rows(scene: &TimerScene, geometry: Geometry) -> Range<i32> {
    let mut rows = 0..0;
    let height = geometry.pixels.1;
    for entity in scene.top_layer() {
        // Hinting and baseline snapping each have a physical-pixel fringe.
        const FRINGE: f32 = 2.0;
        let mut fringe = FRINGE;
        let (bounds, transform) = match entity {
            Entity::FillPath(path, _, transform) => {
                let b = path.bounds();
                ([b.top, b.bottom], transform)
            }
            Entity::StrokePath(path, width, _, transform) => {
                let b = path.bounds();
                // Cover even the tip of an acute miter without expanding the
                // path into an outline. A hairline stays one *device* pixel
                // wide under any scale, so expand it after transforming.
                let miter_radius = 0.5 * Paint::MITER_LIMIT;
                if *width == 0.0 {
                    fringe += miter_radius;
                }
                let reach = width.abs() * miter_radius;
                ([b.top - reach, b.bottom + reach], transform)
            }
            Entity::Image(_, transform) => ([0.0, 1.0], transform),
            Entity::Label(label, _, shadow, transform) => {
                let Some([top, bottom]) = label.0.damage_bounds else {
                    return 0..height;
                };
                (
                    [
                        top,
                        bottom + if shadow.is_some() { SHADOW_OFFSET } else { 0.0 },
                    ],
                    transform,
                )
            }
        };
        let Transform { y, scale_y, .. } = *transform;
        let [a, b] = bounds.map(|v| (v * scale_y + y) * geometry.scale);
        if !a.is_finite() || !b.is_finite() {
            return 0..height;
        }
        rows = union(
            rows,
            ((a.min(b) - fringe).floor() as i32).clamp(0, height)
                ..((a.max(b) + fringe).ceil() as i32).clamp(0, height),
        );
    }
    rows
}
