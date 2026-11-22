//! Widget-side binding to a window's native scroll host. AppKit samples may
//! extend beyond document bounds. Explicit widget requests remain bounded.

use crate::{
    FrameRequest, GuiResult, diagnostics,
    graphics::{Point, Rect},
};

/// Native registration for the borrowed frame's window. A region owns its
/// observation and removes it on drop before the associated window is released.
pub(crate) trait RegionHost {
    fn register(&self, depth: usize) -> GuiResult<Option<Box<dyn Region>>>;
}

/// A mounted region tracks native elastic offsets in logical window coordinates.
/// Its single allocation lasts for the entire mount. Sampling never allocates.
pub(crate) trait Region {
    fn configure(&self, viewport: Rect, extent: (f32, f32));
    fn set_clip(&self, clip: Rect);
    fn offset(&self) -> Point;
    fn move_to(&self, offset: Point);
}

/// Infrastructure carried by the existing frame event. Depth changes only
/// when a viewport forwards the event to its own scrollable content.
#[doc(hidden)]
#[derive(Clone, Copy)]
pub struct Frame<'a> {
    host: &'a dyn RegionHost,
    depth: usize,
}

impl<'a> Frame<'a> {
    pub(crate) const fn new(host: &'a dyn RegionHost) -> Self {
        Self { host, depth: 0 }
    }

    pub(crate) const fn child(self) -> Self {
        Self {
            depth: self.depth + 1,
            ..self
        }
    }
}

enum State {
    AwaitingWindow,
    Retained,
    Native {
        region: Box<dyn Region>,
        sampled: Point,
    },
}

pub(crate) struct Binding(State);

impl Binding {
    pub(crate) const fn new() -> Self {
        Self(if cfg!(native_scroll_regions) {
            State::AwaitingWindow
        } else {
            State::Retained
        })
    }

    pub(crate) fn frame_request(&self) -> FrameRequest {
        // One frame introduces a newly mounted widget to its real window.
        // Subsequent native changes request redraw directly from the host.
        if matches!(self.0, State::AwaitingWindow) {
            FrameRequest::native_mount()
        } else {
            FrameRequest::default()
        }
    }

    pub(crate) fn bind(&mut self, frame: Frame<'_>) {
        if !matches!(self.0, State::AwaitingWindow) {
            return;
        }

        self.0 = match frame.host.register(frame.depth) {
            Ok(Some(region)) => State::Native {
                region,
                sampled: Point::default(),
            },
            Ok(None) => State::Retained,
            Err(error) => {
                diagnostics::report(format_args!("Native scrolling could not attach: {error}"));
                State::Retained
            }
        };
    }

    pub(crate) fn is_native(&self) -> bool {
        matches!(self.0, State::Native { .. })
    }

    pub(crate) fn set_clip(&self, clip: Rect) {
        if let State::Native { region, .. } = &self.0 {
            region.set_clip(clip);
        }
    }

    pub(crate) fn synchronize(
        &mut self,
        viewport: Rect,
        document: (f32, f32),
        current: Point,
    ) -> Option<Point> {
        let State::Native { region, sampled } = &mut self.0 else {
            return None;
        };
        region.configure(viewport, document);

        if current != *sampled {
            // The widget advances its offset for a focus reveal, keyboard
            // request or scrollbar drag. Adopt that destination in AppKit.
            region.move_to(Point::new(
                current
                    .x
                    .clamp(0.0, (document.0 - viewport.width()).max(0.0)),
                current
                    .y
                    .clamp(0.0, (document.1 - viewport.height()).max(0.0)),
            ));
        }

        *sampled = region.offset();
        Some(*sampled)
    }
}

#[cfg(test)]
mod tests {
    use super::{Binding, Frame, GuiResult, Region, RegionHost, State};
    use std::cell::Cell;

    struct Unavailable(Cell<Vec<usize>>);

    impl RegionHost for Unavailable {
        fn register(&self, depth: usize) -> GuiResult<Option<Box<dyn Region>>> {
            let mut calls = self.0.take();
            calls.push(depth);
            self.0.set(calls);
            Ok(None)
        }
    }

    #[test]
    fn a_declined_native_mount_uses_retained_scrolling_without_retrying() {
        let host = Unavailable(Cell::default());
        let nested = Frame::new(&host).child().child();
        let mut binding = Binding(State::AwaitingWindow);
        binding.bind(nested);
        binding.bind(nested);

        assert_eq!(host.0.take(), [2]);
        assert!(matches!(binding.0, State::Retained));
    }
}
