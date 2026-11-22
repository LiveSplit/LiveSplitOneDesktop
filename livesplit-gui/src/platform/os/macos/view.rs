//! Small AppKit view building blocks shared by the native hosts that sit
//! beneath retained windows.
//!
//! This module owns no window, host or retained state; each host creates and
//! releases its own views. Everything here runs on the AppKit main thread.

use crate::graphics::Rect;
use objc2::{
    MainThreadMarker, MainThreadOnly, define_class, msg_send, rc::Retained,
    runtime::NSObjectProtocol,
};
use objc2_app_kit::NSView;
use objc2_foundation::{NSPoint, NSRect, NSSize};

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "LiveSplitGuiScrollDocument"]
    struct ScrollDocument;

    // SAFETY: NSView provides NSObjectProtocol on the AppKit thread.
    unsafe impl NSObjectProtocol for ScrollDocument {}

    impl ScrollDocument {
        #[unsafe(method(isFlipped))]
        fn flipped(&self) -> bool {
            true
        }
    }
);

/// An empty document view whose origin is its top-left corner, matching the
/// retained layout's top-to-bottom coordinates. A scroll view's clip origin is
/// then the retained scroll offset directly, with no flipping per sample.
pub(crate) fn flipped_document(mtm: MainThreadMarker) -> Retained<NSView> {
    // SAFETY: This subclass only sets the top-to-bottom coordinate convention.
    let document: Retained<ScrollDocument> = unsafe {
        msg_send![super(ScrollDocument::alloc(mtm).set_ivars(())), initWithFrame: NSRect::ZERO]
    };
    document.into_super()
}

/// Place a logical rectangle from winit's top-left window space in `root`'s
/// own coordinates. Winit's view may or may not be flipped, so the vertical
/// origin is derived from the view rather than assumed.
pub(crate) fn frame_in(root: &NSView, rect: Rect) -> NSRect {
    let bounds = root.bounds();
    let top = if root.isFlipped() {
        bounds.origin.y + f64::from(rect.top)
    } else {
        bounds.max().y - f64::from(rect.bottom)
    };
    NSRect::new(
        NSPoint::new(bounds.origin.x + f64::from(rect.left), top),
        NSSize::new(f64::from(rect.width()), f64::from(rect.height())),
    )
}
