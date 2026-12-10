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
    /// Space occupied by a visible scrollbar. Overlay scrollbars occupy zero.
    fn scrollbars(&self) -> NativeScrollbars;
    fn configure(&self, frame: Rect, viewport: Rect, extent: (f32, f32));
    fn set_clip(&self, clip: Rect);
    fn offset(&self) -> Point;
    fn move_to(&self, offset: Point);
}

/// Native scrollbar layout in logical window coordinates. Either scrollbar
/// can make the other necessary. The frame includes both, while the viewport
/// is the part available for content, focus reveals and bounded scrolling.
#[derive(Clone, Copy)]
pub(crate) struct NativeScrollbars {
    pub(crate) width: f32,
    pub(crate) height: f32,
}

impl NativeScrollbars {
    pub(crate) fn viewport(self, frame: Rect, document: (f32, f32)) -> Rect {
        let horizontal = document.0 > frame.width();
        let vertical = document.1 > frame.height() - if horizontal { self.height } else { 0.0 };
        let width = (frame.width() - if vertical { self.width } else { 0.0 }).max(0.0);
        let height = (frame.height() - if document.0 > width { self.height } else { 0.0 }).max(0.0);
        Rect::from_xywh(frame.left, frame.top, width, height)
    }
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

#[cfg(any(test, feature = "test-support"))]
impl Frame<'static> {
    /// Deliver an owner frame in a windowless test. Viewports use retained
    /// scrolling just as they would when the native host declines a region.
    pub fn for_widget_test() -> Self {
        struct NoRegions;

        impl RegionHost for NoRegions {
            fn register(&self, _depth: usize) -> GuiResult<Option<Box<dyn Region>>> {
                Ok(None)
            }
        }

        Self::new(&NoRegions)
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

    pub(crate) fn scrollbars(&self) -> Option<NativeScrollbars> {
        match &self.0 {
            State::Native { region, .. } => Some(region.scrollbars()),
            _ => None,
        }
    }

    pub(crate) fn set_clip(&self, clip: Rect) {
        if let State::Native { region, .. } = &self.0 {
            region.set_clip(clip);
        }
    }

    pub(crate) fn synchronize(
        &mut self,
        frame: Rect,
        viewport: Rect,
        document: (f32, f32),
        current: Point,
    ) -> Option<Point> {
        let State::Native { region, sampled } = &mut self.0 else {
            return None;
        };
        region.configure(frame, viewport, document);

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

    #[test]
    fn native_scrollbars_reserve_only_the_space_the_platform_needs() {
        use super::{NativeScrollbars, Rect};

        let frame = Rect::from_xywh(12.0, 18.0, 100.0, 80.0);
        let bars = NativeScrollbars {
            width: 15.0,
            height: 13.0,
        };
        for (extent, size) in [
            ((100.0, 80.0), (100.0, 80.0)),
            ((80.0, 90.0), (85.0, 80.0)),
            ((110.0, 60.0), (100.0, 67.0)),
            // A legacy scrollbar on either axis can induce overflow on the other.
            ((90.0, 81.0), (85.0, 67.0)),
            ((101.0, 70.0), (85.0, 67.0)),
        ] {
            assert_eq!(
                bars.viewport(frame, extent),
                Rect::from_xywh(12.0, 18.0, size.0, size.1)
            );
        }
        let overlay = NativeScrollbars {
            width: 0.0,
            height: 0.0,
        };
        assert_eq!(overlay.viewport(frame, (200.0, 160.0)), frame);
    }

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
