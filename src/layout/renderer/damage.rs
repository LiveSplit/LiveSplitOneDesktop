//! Tracks top-layer ink for each reusable timer buffer. The presenter supplies
//! its age. The painter restores the device rectangles before drawing live ink.
//! All bounds are in the window's uniform scale, with its origin at (0, 0).

use crate::layout::renderer::{TimerEntity, shadows};
use livesplit_core::rendering::Entity;
use livesplit_gui::graphics::{Backend, IRect, Paint, Rect};
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    mem,
};

/// One coordinate system for the scene and its cached device pixels. A logical
/// resize can change layout even if rounding gives the same physical size.
#[derive(Clone, Copy, PartialEq)]
pub struct Viewport {
    pub scale: f32,
    pub pixels: IRect,
    logical: [f32; 2],
}

impl Viewport {
    /// Use the same positive device scale and logical size as the scene draw.
    pub fn new(logical: [f32; 2], scale: f32) -> Self {
        let [width, height] = logical.map(|v| (v * scale).round() as i32);
        Self {
            logical,
            scale,
            pixels: IRect::new(0, 0, width, height),
        }
    }

    fn ink(self, entity: &TimerEntity) -> IRect {
        // Hinting and baseline snapping can each reach beyond geometric ink.
        let mut fringe = 2.0;
        let (rect, transform) = match entity {
            Entity::FillPath(path, _, t) => (path.bounds(), t),
            Entity::StrokePath(path, width, _, t) => {
                let miter_radius = 0.5 * Paint::MITER_LIMIT;
                if *width == 0.0 {
                    // Hairlines are one physical pixel wide at any scale.
                    fringe += miter_radius;
                }
                let reach = width.abs() * miter_radius;
                (path.bounds().with_outset((reach, reach)), t)
            }
            Entity::Image(_, t) => (Rect::from_wh(1.0, 1.0), t),
            Entity::Label(label, _, shadow, t) => {
                let Some(mut bounds) = label.0.damage_bounds else {
                    return self.pixels;
                };
                if bounds.is_empty() {
                    return IRect::default();
                }
                if shadow.is_some() {
                    bounds.join(bounds.with_offset((shadows::OFFSET, shadows::OFFSET)));
                    fringe += shadows::halo(t.scale_x.abs().min(t.scale_y.abs()) * self.scale);
                }
                (bounds, t)
            }
        };
        let [x1, x2] =
            [rect.left, rect.right].map(|x| (transform.x + transform.scale_x * x) * self.scale);
        let [y1, y2] =
            [rect.top, rect.bottom].map(|y| (transform.y + transform.scale_y * y) * self.scale);
        if ![x1, x2, y1, y2].into_iter().all(f32::is_finite) {
            return self.pixels;
        }
        Rect::new(x1.min(x2), y1.min(y2), x1.max(x2), y1.max(y2))
            .with_outset((fringe, fringe))
            .round_out()
            .intersection(self.pixels)
            .unwrap_or_default()
    }
}

/// A few disjoint live values are common (timers, split deltas). Bound both
/// the stack space and the number of native copies for complex layouts.
#[derive(Default)]
pub struct Regions {
    rects: [IRect; 8],
    count: usize,
}

impl Regions {
    fn single(rect: IRect) -> Self {
        let mut regions = Self::default();
        regions.add(rect);
        regions
    }

    /// Nonempty device rectangles to replace. Some can overlap.
    pub fn as_slice(&self) -> &[IRect] {
        &self.rects[..self.count]
    }

    /// Whether clearing the damage removes any of this item's current ink.
    pub fn touches(&self, bounds: IRect) -> bool {
        self.as_slice()
            .iter()
            .any(|rect| rect.intersection(bounds).is_some())
    }

    fn partially_covers(&self, bounds: IRect) -> bool {
        let mut intersects = false;
        for rect in self.as_slice() {
            if let Some(overlap) = rect.intersection(bounds) {
                if overlap == bounds {
                    return false;
                }
                intersects = true;
            }
        }
        intersects
    }

    fn include_overlapping_ink(&mut self, items: &[Ink], window: IRect) {
        if self.as_slice().is_empty() {
            return;
        }
        // Replaying an antialiased path through a clip can round its coverage
        // differently at the clip edge (observed on Skia raster at 150% DPI).
        // Include the entire ink of any intersecting foreground item instead.
        // A second pass catches neighbors earlier in paint order. For longer
        // chains a whole-base copy bounds planning at two linear scans.
        for _ in 0..2 {
            let mut expanded = false;
            for item in items {
                if self.partially_covers(item.bounds) {
                    self.add(item.bounds);
                    expanded = true;
                }
            }
            if !expanded {
                return;
            }
        }
        *self = Self::single(window);
    }

    fn add(&mut self, mut rect: IRect) {
        if rect.is_empty() {
            return;
        }

        // Merge when one enclosing copy costs no more pixels than two copies.
        // Repeat because the enlarged rectangle can absorb an earlier one.
        let area = |r: IRect| r.width() as u64 * r.height() as u64;
        let mut i = 0;
        while i < self.count {
            let old = self.rects[i];
            let union = old.union(rect);
            if area(union) <= area(old) + area(rect) {
                self.count -= 1;
                self.rects[i] = self.rects[self.count];
                rect = union;
                i = 0;
            } else {
                i += 1;
            }
        }
        if self.count == self.rects.len() {
            rect = self.as_slice().iter().copied().fold(rect, IRect::union);
            self.count = 0;
        }
        self.rects[self.count] = rect;
        self.count += 1;
    }
}

/// Granularity at which a rendering target benefits from restoring pixels.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Policy {
    Rows,
    Items,
}

impl Policy {
    pub fn for_target(backend: Backend, gpu: bool) -> Self {
        // On Skia/D3D12 a single band is one contiguous texture copy, and
        // comparing the whole top layer avoids tracking and dispatching each
        // item separately. The GPU can copy those extra pixels cheaply. In
        // optimized, GPU-synchronized tests on an RTX 4090, rectangles had
        // no repeatable advantage on a 360×720 timer. With two distant timers
        // on a 1280×720 surface, rectangles took about 3% longer in three
        // repeated runs. Remeasure completed frames on representative GPUs
        // before switching: the number of pixels restored alone is misleading.
        // Raster Skia and both Direct2D paths benefited from per-item damage.
        match (backend, gpu) {
            (Backend::Skia, true) => Self::Rows,
            (Backend::Skia, false) | (Backend::Direct2D, _) => Self::Items,
        }
    }
}

// Age one is the preceding frame, age two the other buffer of a flip chain.
// Older buffers can still restore the entire cached bottom layer.
const HISTORY: usize = 2;

/// A content fingerprint and its conservative, window-clipped pixel bounds.
#[derive(Default, Clone, Copy)]
pub struct Ink {
    hash: u64,
    pub bounds: IRect,
}

#[derive(Default)]
struct Items {
    frames: [Vec<Ink>; HISTORY],
    scratch: Vec<Ink>,
}

enum Tracking {
    Rows([Ink; HISTORY]),
    Items(Items),
}

/// Only successful frames within the current bottom layer and coordinate
/// system can supply previous ink. Buffers with unknown pixels need a full base.
pub struct History {
    tracking: Tracking,
    valid: usize,
}

impl Default for History {
    fn default() -> Self {
        Self {
            tracking: Tracking::Items(Items::default()),
            valid: 0,
        }
    }
}

impl History {
    /// Forget stale buffer contents, retaining allocated item storage across
    /// layout changes. A GPU/software switch can also change the damage policy.
    pub fn reset(&mut self, policy: Policy) {
        self.valid = 0;
        match (&self.tracking, policy) {
            (Tracking::Items(_), Policy::Rows) => {
                self.tracking = Tracking::Rows(Default::default())
            }
            (Tracking::Rows(_), Policy::Items) => self.tracking = Tracking::Items(Items::default()),
            _ => {}
        }
    }

    /// Advance history for the acquired buffer. Age zero and ages beyond
    /// retained history require restoring the whole viewport.
    pub fn update(&mut self, top: &[TimerEntity], viewport: Viewport, age: u8) -> Regions {
        let previous = usize::from(age).checked_sub(1).filter(|&i| i < self.valid);
        self.valid = (self.valid + 1).min(HISTORY);
        match &mut self.tracking {
            Tracking::Rows(frames) => {
                let hash = fingerprint(top);
                let old = previous.map(|i| frames[i]);
                let (current, damage) = if let Some(same) = old.filter(|ink| ink.hash == hash) {
                    (same, IRect::default())
                } else {
                    let mut band = top
                        .iter()
                        .map(|e| viewport.ink(e))
                        .fold(IRect::default(), IRect::union);
                    if !band.is_empty() {
                        band.left = 0;
                        band.right = viewport.pixels.right;
                    }
                    (
                        Ink { hash, bounds: band },
                        old.map_or(viewport.pixels, |ink| ink.bounds.union(band)),
                    )
                };
                frames.rotate_right(1);
                frames[0] = current;
                Regions::single(damage)
            }
            Tracking::Items(items) => items.update(top, viewport, previous),
        }
    }

    /// Ordered bounds aligned with the current top entities. Row rendering
    /// always draws the entire top layer and has no per-item state.
    pub fn items(&self) -> Option<&[Ink]> {
        match &self.tracking {
            Tracking::Items(items) => Some(&items.frames[0]),
            Tracking::Rows(_) => None,
        }
    }
}

fn fingerprint<T: Hash + ?Sized>(value: &T) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

impl Items {
    fn update(
        &mut self,
        top: &[TimerEntity],
        viewport: Viewport,
        previous: Option<usize>,
    ) -> Regions {
        let old = previous.map_or(&[][..], |i| &self.frames[i][..]);
        let mut damage = Regions::default();
        self.scratch.clear();
        // Compare by draw position. An insertion, removal or reorder also
        // dirties displaced entries, preserving compositing order without IDs.
        for (i, entity) in top.iter().enumerate() {
            let hash = fingerprint(entity);
            let before = old.get(i);
            let ink = if let Some(same) = before.filter(|ink| ink.hash == hash) {
                *same
            } else {
                let bounds = viewport.ink(entity);
                if previous.is_some() {
                    if let Some(before) = before {
                        damage.add(before.bounds);
                    }
                    damage.add(bounds);
                }
                Ink { hash, bounds }
            };
            self.scratch.push(ink);
        }
        for removed in old.iter().skip(top.len()) {
            damage.add(removed.bounds);
        }
        if previous.is_some() {
            damage.include_overlapping_ink(&self.scratch, viewport.pixels);
        }

        // Recycle the oldest allocation for the next frame. Unchanged steady
        // state needs no per-frame allocation, even with many top-layer items.
        self.frames.rotate_right(1);
        mem::swap(&mut self.frames[0], &mut self.scratch);
        if previous.is_none() {
            Regions::single(viewport.pixels)
        } else {
            damage
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distant_items_stay_separate_and_excess_fragmentation_has_bounded_cost() {
        let item = |i| IRect::new(i * 10, i * 10, i * 10 + 2, i * 10 + 2);
        let mut regions = Regions::default();
        regions.add(item(0));
        regions.add(item(1));
        regions.add(item(0));
        assert_eq!(regions.as_slice().len(), 2);
        assert!(!regions.touches(IRect::new(5, 5, 7, 7)));

        for i in 2..30 {
            regions.add(item(i));
        }
        assert!(regions.count <= regions.rects.len());
        for i in 0..30 {
            assert!(
                regions
                    .as_slice()
                    .iter()
                    .any(|r| r.intersection(item(i)) == Some(item(i)))
            );
        }
    }

    #[test]
    fn overlapping_ink_is_covered_even_across_a_long_reverse_chain() {
        let window = IRect::new(0, 0, 100, 100);
        let items: Vec<_> = (0..10)
            .rev()
            .map(|i| Ink {
                bounds: IRect::new(i * 5, 10, i * 5 + 8, 20),
                hash: 0,
            })
            .collect();
        let mut regions = Regions::single(IRect::new(0, 10, 3, 20));
        regions.include_overlapping_ink(&items, window);
        assert_eq!(regions.as_slice(), &[window]);
    }
}
