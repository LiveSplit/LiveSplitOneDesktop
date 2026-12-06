//! Hosts AppKit's scrollbars above retained and native editor content. The
//! window owns sibling ordering; each region clips its own native view to the
//! parent's visible area. Only real scroller hits participate in native input.

use crate::host::scroll::NativeScrollbars;
use objc2::{
    ClassType, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, rc::Retained,
};
use objc2_app_kit::{
    NSBorderType, NSControlSize, NSScrollView, NSScroller, NSScrollerStyle, NSView,
    NSWindowOrderingMode,
};
use objc2_foundation::{NSObjectProtocol, NSPoint, NSRect, NSSize};
use std::{cell::Cell, rc::Rc};

pub(crate) struct State {
    blocked: Rc<Cell<bool>>,
    depth: usize,
}

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "LiveSplitGuiScrollerClip"]
    #[ivars = State]
    pub(crate) struct Clip;

    // SAFETY: NSView conforms to NSObjectProtocol on the AppKit thread.
    unsafe impl NSObjectProtocol for Clip {}

    impl Clip {
        #[unsafe(method(isFlipped))]
        fn flipped(&self) -> bool {
            true
        }

        #[unsafe(method_id(hitTest:))]
        fn hit_test(&self, point: NSPoint) -> Option<Retained<NSView>> {
            if self.ivars().blocked.get() {
                None
            } else {
                // SAFETY: NSView's hitTest: has this signature. Let AppKit
                // decide whether a fading overlay currently takes hits.
                let hit: Option<Retained<NSView>> =
                    unsafe { msg_send![super(self), hitTest: point] };
                hit.filter(|view| is_scroller(view))
            }
        }
    }
);

fn is_scroller(hit: &NSView) -> bool {
    if hit.downcast_ref::<NSScroller>().is_some() {
        return true;
    }
    // A scroller may have private child views. Stop at the scroll view (or
    // its outer clip) rather than walking the rest of the window hierarchy.
    if hit.downcast_ref::<NSScrollView>().is_some() || hit.downcast_ref::<Clip>().is_some() {
        return false;
    }
    // SAFETY: AppKit is hit-testing an attached view tree on its main thread.
    // The hierarchy stays alive for this synchronous walk.
    unsafe { hit.superview() }.is_some_and(|parent| is_scroller(&parent))
}

impl Clip {
    pub(crate) fn mount(root: &NSView, depth: usize, blocked: Rc<Cell<bool>>) -> Retained<Self> {
        // SAFETY: Initialize this NSView subclass with its declared ivars.
        let clip: Retained<Self> = unsafe {
            msg_send![
                super(Self::alloc(root.mtm()).set_ivars(State { blocked, depth })),
                initWithFrame: NSRect::ZERO
            ]
        };
        clip.setClipsToBounds(true);
        clip.setHidden(true);
        // Parent bars remain reachable where nested viewports meet. Ordinary
        // editor views stay below all bars, including those mounted earlier.
        insert_below_scrollers(root, &clip, |other| other.ivars().depth < depth);
        clip
    }
}

pub(crate) fn add_content_view(root: &NSView, view: &NSView) {
    insert_below_scrollers(root, view, |_| true);
}

fn insert_below_scrollers(root: &NSView, view: &NSView, below: impl Fn(&Clip) -> bool) {
    let siblings = root.subviews();
    for sibling in siblings.iter() {
        if sibling.downcast_ref::<Clip>().is_some_and(&below) {
            root.addSubview_positioned_relativeTo(
                view,
                NSWindowOrderingMode::Below,
                Some(&sibling),
            );
            return;
        }
    }
    root.addSubview(view);
}

/// Ask the same AppKit tiler that places the bars. Its answer includes the
/// separator of a legacy scrollbar and is zero for overlay scrollbars.
pub(crate) fn metrics(style: NSScrollerStyle, mtm: MainThreadMarker) -> NativeScrollbars {
    // SAFETY: Both classes are Apple's standard NSScroller, exactly the
    // classes installed by this borderless, regular-size NSScrollView.
    let size = unsafe {
        NSScrollView::frameSizeForContentSize_horizontalScrollerClass_verticalScrollerClass_borderType_controlSize_scrollerStyle(
            NSSize::ZERO, Some(NSScroller::class()), Some(NSScroller::class()),
            NSBorderType::NoBorder, NSControlSize::Regular, style, mtm)
    };
    NativeScrollbars {
        width: size.width as f32,
        height: size.height as f32,
    }
}
