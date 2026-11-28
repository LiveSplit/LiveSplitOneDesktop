//! Text transfers between native drag sessions and editable GUI controls.
//! Hover only reports insertion geometry. The target edits on drop, and
//! only a field in the originating window may acknowledge a move. A native
//! destination in another editor or application receives a text export.

use crate::graphics::{Point, Rect};
use dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use std::{cell::Cell, rc::Rc};

/// Identity and original contents of an editable drag. Only the initiating
/// field retains a weak reference. External text cannot impersonate it.
pub struct TextDragOrigin {
    pub(crate) text: String,
}

impl TextDragOrigin {
    /// The selected plain text offered to native destinations.
    pub fn text(&self) -> &str {
        &self.text
    }
}

/// Operation negotiated between the source and destination.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Operation {
    Copy,
    Move,
}

/// A synchronous hit test or insertion. A field claims the request by
/// reporting its clipped caret. Hover never changes keyboard focus.
#[derive(Clone, Copy)]
pub struct TextDrop<'a> {
    pub(crate) position: Point,
    pub(crate) operation: Operation,
    pub(crate) origin: Option<&'a Rc<TextDragOrigin>>,
    pub(crate) text: Option<&'a str>,
    pub(crate) caret: &'a Cell<Option<Rect>>,
}

impl TextDrop<'_> {
    /// A move acknowledges source deletion only after the target inserts successfully.
    pub fn operation(self) -> Operation {
        self.operation
    }

    /// Identity of an editable source in the same native window.
    pub fn origin(&self) -> Option<&Rc<TextDragOrigin>> {
        self.origin
    }

    /// The text to insert on release. Hover queries carry no payload.
    pub fn text(&self) -> Option<&str> {
        self.text
    }

    /// Claim the drop at this visible window-local caret. Call only after
    /// hit testing and, on release, successfully applying the edit.
    pub fn accept(self, caret: Rect) {
        self.caret.set(Some(caret));
    }

    /// Pointer position in logical window coordinates, independent of mouse capture.
    pub fn position(self) -> Point {
        self.position
    }

    /// True only for the release that inserts text, never for a hover query.
    pub fn is_insertion(self) -> bool {
        self.text.is_some()
    }

    /// Whether a destination has claimed this request during dispatch.
    pub fn accepted(self) -> bool {
        self.caret.get().is_some()
    }

    /// A second field can remove the original only as part of the same
    /// window's successful insertion. A foreign target's native move effect
    /// alone says nothing about which editor, if any, accepted the text.
    pub(crate) fn moved_origin(&self) -> Option<&Rc<TextDragOrigin>> {
        self.origin
            .filter(|_| self.operation == Operation::Move && self.is_insertion() && self.accepted())
    }
}

/// Native drag services for a borrowed window, on its event-loop thread.
pub trait TextDragSource {
    /// Motion required on either axis from the press, in logical pixels.
    fn threshold(&self) -> LogicalSize<f32>;

    /// Current physical pixels per logical pixel for rendering the preview.
    fn image_scale(&self) -> f64;

    /// Queue a copy from a held primary mouse button. The native backend
    /// owns the payload throughout tracking, including outside the source app.
    /// Return before dispatching any further events to the source widget.
    fn start(&self, text: String, image: Option<TextDragImage>);

    /// A writable source can remove the original after a negotiated move.
    /// Copy-only backends retain the ordinary text export behavior.
    fn start_editable(&self, origin: Rc<TextDragOrigin>, image: Option<TextDragImage>) {
        self.start(origin.text.clone(), image);
    }
}

/// Straight-alpha BGRA pixels and the pointer's offset within them.
pub struct TextDragImage {
    size: PhysicalSize<i32>,
    hotspot: PhysicalPosition<i32>,
    pixels: Vec<u8>,
}

impl TextDragImage {
    /// Returns None if the image is empty, truncated or the hotspot lies outside it.
    pub fn new(
        size: PhysicalSize<i32>,
        hotspot: PhysicalPosition<i32>,
        pixels: Vec<u8>,
    ) -> Option<Self> {
        let bytes = usize::try_from(size.width)
            .ok()?
            .checked_mul(usize::try_from(size.height).ok()?)?
            .checked_mul(4)?;
        (pixels.len() == bytes
            && (0..size.width).contains(&hotspot.x)
            && (0..size.height).contains(&hotspot.y))
        .then_some(Self {
            size,
            hotspot,
            pixels,
        })
    }

    /// Bitmap dimensions in physical pixels.
    pub fn size(&self) -> PhysicalSize<i32> {
        self.size
    }

    /// Physical pixel under the pointer, relative to the bitmap's top left.
    pub fn hotspot(&self) -> PhysicalPosition<i32> {
        self.hotspot
    }

    /// Transfer ownership to a backend which needs a different channel order.
    #[cfg(winit_backend)]
    pub(crate) fn into_pixels(self) -> Vec<u8> {
        self.pixels
    }

    /// Tightly packed BGRA rows from top to bottom, with straight alpha.
    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }
}

/// Preserve the original selection until movement leaves the system's drag
/// tolerance. Releasing inside it remains an ordinary caret-placement click.
#[derive(Clone, Copy)]
pub(crate) struct Pending {
    pub origin: Point,
    threshold: LogicalSize<f32>,
}

impl Pending {
    pub fn new(origin: Point, source: &dyn TextDragSource) -> Self {
        Self {
            origin,
            threshold: source.threshold(),
        }
    }

    pub fn crossed(self, point: Point) -> bool {
        let delta = point - self.origin;
        delta.x.abs() >= self.threshold.width || delta.y.abs() >= self.threshold.height
    }
}

#[cfg(test)]
pub(crate) mod fixtures {
    use super::*;
    use std::cell::RefCell;

    /// An in-memory drop target with a fixed four-pixel drag tolerance.
    #[derive(Default)]
    pub(crate) struct Receiver(pub RefCell<Vec<(String, Option<TextDragImage>)>>);

    impl TextDragSource for Receiver {
        fn threshold(&self) -> LogicalSize<f32> {
            LogicalSize::new(4.0, 4.0)
        }

        fn image_scale(&self) -> f64 {
            1.5
        }

        fn start(&self, text: String, image: Option<TextDragImage>) {
            self.0.borrow_mut().push((text, image));
        }
    }
}
