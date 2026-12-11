//! A single local file offered at a window-relative pointer position. Widgets
//! claim only their visible bounds. A hover never opens or reads the file.

use crate::graphics::{Point, Rect};
use std::{cell::Cell, path::Path};

/// A borrowed offer valid only during the native drag callback.
#[derive(Clone, Copy)]
pub struct FileDrop<'a> {
    pub(crate) position: Point,
    path: &'a Path,
    released: bool,
    pub(crate) target: &'a Cell<Option<Rect>>,
    viewport: Option<Rect>,
}

impl<'a> FileDrop<'a> {
    /// Construct one synchronous hit test. The caller owns the feedback slot
    /// and uses the claimed rectangle for native copy feedback and painting.
    pub fn new(
        position: Point,
        path: &'a Path,
        released: bool,
        target: &'a Cell<Option<Rect>>,
    ) -> Self {
        Self {
            position,
            path,
            released,
            target,
            viewport: None,
        }
    }

    pub(crate) fn clipped(mut self, mut bounds: Rect) -> Self {
        if let Some(outer) = self.viewport
            && !bounds.intersect(outer)
        {
            bounds = Rect::new_empty();
        }
        self.viewport = Some(bounds);
        self
    }

    /// Only the final hit test may inspect the filesystem. Use this inside
    /// the acceptance predicate to reject an invalid release before claiming
    /// the native copy, without doing I/O on every pointer movement.
    pub fn is_release(self) -> bool {
        self.released
    }

    /// Claim the first visible matching control. Construct its command only
    /// on release, so pointer motion requires no path copies or file access.
    pub fn accept<M>(
        self,
        mut bounds: Rect,
        accepts: impl FnOnce(&Path) -> bool,
        on_drop: impl FnOnce(&Path) -> M,
    ) -> Option<M> {
        if self.target.get().is_some()
            || self.viewport.is_some_and(|clip| !bounds.intersect(clip))
            || !bounds.contains(self.position)
            || !accepts(self.path)
        {
            return None;
        }
        self.target.set(Some(bounds));
        self.released.then(|| on_drop(self.path))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_visible_matching_target_is_highlighted_and_only_release_imports() {
        let control = Rect::from_xywh(0.0, 0.0, 60.0, 60.0);
        let clip = Rect::from_xywh(10.0, 20.0, 30.0, 30.0);
        for (at, released, eligible, accepted) in [
            ((8.0, 30.0), false, true, false),
            ((30.0, 30.0), false, false, false),
            ((30.0, 30.0), false, true, true),
            ((30.0, 30.0), true, true, true),
        ] {
            let target = Cell::new(None);
            let path = Path::new("fixture.png");
            let drop = FileDrop::new(Point::from(at), path, released, &target)
                .clipped(control)
                .clipped(clip);
            assert_eq!(
                drop.accept(control, |_| eligible, Path::to_path_buf),
                (accepted && released).then(|| path.to_owned())
            );
            assert_eq!(target.get(), accepted.then_some(clip));
            if accepted {
                assert!(
                    drop.accept(control, |_| true, |_| panic!("already claimed"))
                        .is_none()
                );
            }
        }
    }
}
