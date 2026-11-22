//! Widget-side binding to a window's native scroll host. AppKit samples may
//! extend beyond document bounds. Explicit widget requests remain bounded.

use crate::{
    FrameRequest, diagnostics,
    graphics::{Point, Rect},
    platform::controls::scroll_regions::{self as scroll, Host, Region},
};

/// Infrastructure carried by the existing frame event. Depth changes only
/// when a viewport forwards the event to its own scrollable content.
#[doc(hidden)]
#[derive(Clone, Copy)]
pub struct Frame<'a> {
    host: &'a Host,
    depth: usize,
}

impl<'a> Frame<'a> {
    pub(crate) const fn new(host: &'a Host) -> Self {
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
    Native { region: Region, sampled: Point },
}

pub(crate) struct Binding(State);

impl Binding {
    pub(crate) const fn new() -> Self {
        Self(if scroll::SUPPORTED {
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
