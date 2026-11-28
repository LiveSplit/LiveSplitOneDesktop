//! AppKit switches drawn over retained toggle tracks.
//!
//! Each painted toggle gets one `NSSwitch`, clipped to the toggle's visible
//! area and placed as a subview of winit's view, above the Skia layer. AppKit
//! then supplies the real control: its appearance, accent color, knob
//! animation, press feedback and dragging. The retained toggle keeps its label,
//! keyboard operation, focus outline and accessibility node.
//!
//! This host owns the native views and their teardown. It does not own toggle
//! state: a native click only records the chosen value in the toggle's slot and
//! requests a redraw, and the runner delivers it to the toggle as input. The switch
//! is hidden from accessibility and refuses first responder, so assistive
//! technology and keyboard focus see exactly one switch, the retained one.
//!
//! AppKit delivers clicks to the switch directly, before winit sees them, so
//! the runner's modal guard never would. While a modal dialog blocks the
//! window, the switches' containers stop taking hits: clicks then reach
//! winit's view, and the guard refocuses the dialog as for any other input.
//!
//! Callers present on the UI thread after a successful Skia frame, so the
//! native view and the retained label never disagree about layout.

use crate::{
    GuiResult,
    graphics::{Rect, Size},
    host::switch::{Candidate, Geometry, Slot},
    platform::{
        backend::{NativeWindow, WeakNativeWindow},
        os::macos::{scrollers, view::frame_in},
        windowing::NativeWindowOps,
    },
};
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, rc::Retained, sel,
};
use objc2_app_kit::{
    NSAccessibility, NSControlStateValueOff, NSControlStateValueOn, NSSwitch, NSView,
};
use objc2_foundation::{NSObject, NSObjectProtocol, NSPoint, NSRect};
use std::{
    cell::Cell,
    collections::{HashMap, hash_map::Entry},
    io,
    rc::{Rc, Weak},
    sync::OnceLock,
};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

pub(crate) const SUPPORTED: bool = true;

/// The system's own switch size, so retained layout reserves exactly the
/// space the native control draws in. It differs between macOS releases
/// (macOS 26 switches are larger than earlier ones), hence the runtime query.
///
/// The size is a constant of the running system, but measuring it creates a
/// throwaway view, and themes ask for it whenever they build a toggle style.
/// It is therefore measured once and kept in a write-once cell: the only
/// process-wide state here, immutable after that first measurement.
///
/// Off the main thread (for example in unit tests) no AppKit view may be
/// created; callers then keep their own track size, and nothing is cached.
pub(crate) fn track_size() -> Option<Size> {
    static TRACK: OnceLock<Option<Size>> = OnceLock::new();
    if let Some(size) = TRACK.get() {
        return *size;
    }

    let mtm = MainThreadMarker::new()?;
    let native = NSSwitch::new(mtm).intrinsicContentSize();
    let size = (native.width > 0.0 && native.height > 0.0)
        .then(|| Size::new(native.width as f32, native.height as f32));
    *TRACK.get_or_init(|| size)
}

type SlotId = *const Slot;

pub(crate) struct Host {
    window: WeakNativeWindow,
    views: HashMap<SlotId, Mounted>,
    // Shared with every mounted switch's container, which stops taking hits
    // while a modal dialog blocks this window.
    blocked: Rc<Cell<bool>>,
}

impl Host {
    pub(crate) fn new(window: &NativeWindow) -> Self {
        Self {
            window: window.downgrade(),
            views: HashMap::new(),
            blocked: Rc::default(),
        }
    }

    /// Whether a modal dialog blocks this window's input. Blocked switches
    /// let clicks fall through to winit's view, where the modal guard runs.
    pub(crate) fn set_input_blocked(&self, blocked: bool) {
        self.blocked.set(blocked);
    }

    /// A toggle slot with a native click awaiting delivery, if any.
    pub(crate) fn next_pending_activation(&self) -> Option<Rc<Slot>> {
        self.views
            .values()
            .filter_map(|view| view.slot.upgrade())
            .find(|slot| slot.has_activation())
    }

    /// Apply one frame's painted toggles. Returns true when a switch was newly
    /// mounted, because its toggle must then repaint without its Skia track.
    ///
    /// A toggle that was not painted this frame (scrolled out of a culling
    /// viewport, or inside a collapsed section) keeps its switch, hidden. This
    /// avoids recreating views while scrolling. Only a dropped toggle retires
    /// its switch; the host's weak slot reference observes that.
    pub(crate) fn present(&mut self, projections: &[Candidate]) -> GuiResult<bool> {
        self.views.retain(|_, view| view.slot.strong_count() != 0);
        for view in self.views.values_mut() {
            view.presented = false;
        }

        let mut mounted = false;
        for candidate in projections {
            // The slot's allocation outlives this key: the mounted view keeps a
            // weak reference to it, so the address cannot be reused meanwhile.
            let view = match self.views.entry(Rc::as_ptr(&candidate.slot)) {
                Entry::Occupied(entry) => entry.into_mut(),
                Entry::Vacant(entry) => {
                    let Some(view) = Mounted::new(&self.window, candidate, &self.blocked)? else {
                        continue;
                    };
                    mounted = true;
                    entry.insert(view)
                }
            };
            view.presented = true;
            view.configure(candidate.geometry);
        }

        for view in self.views.values() {
            view.clip.setHidden(!view.presented);
        }
        Ok(mounted)
    }
}

struct Action {
    slot: Weak<Slot>,
    window: WeakNativeWindow,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "LiveSplitGuiRetainedSwitchTarget"]
    #[ivars = Action]
    struct Target;

    // SAFETY: NSObject supplies the inherited protocol implementation.
    unsafe impl NSObjectProtocol for Target {}

    impl Target {
        #[unsafe(method(toggleRetainedSwitch:))]
        fn toggled(&self, sender: &NSSwitch) {
            // AppKit calls this from its own event dispatch, never while the
            // runner holds the widget tree. Touch only the slot and the window:
            // the redraw delivers the click as input before its frame.
            let action = self.ivars();
            if let Some(slot) = action.slot.upgrade() {
                slot.activate(sender.state() == NSControlStateValueOn);
                if let Some(window) = action.window.upgrade() {
                    window.request_redraw();
                }
            }
        }
    }
);

define_class!(
    /// A switch's container: flipped, so the control is placed from the
    /// track's top-left corner, and closed to hits while input is blocked.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "LiveSplitGuiRetainedSwitchClip"]
    #[ivars = Rc<Cell<bool>>]
    struct Clip;

    // SAFETY: NSView provides NSObjectProtocol on the AppKit thread.
    unsafe impl NSObjectProtocol for Clip {}

    impl Clip {
        #[unsafe(method(isFlipped))]
        fn flipped(&self) -> bool {
            true
        }

        #[unsafe(method_id(hitTest:))]
        fn hit_test(&self, point: NSPoint) -> Option<Retained<NSView>> {
            if self.ivars().get() {
                None
            } else {
                // SAFETY: Forward to NSView's own hit testing, same signature.
                unsafe { msg_send![super(self), hitTest: point] }
            }
        }
    }
);

struct Mounted {
    root: Retained<NSView>,
    clip: Retained<Clip>,
    control: Retained<NSSwitch>,
    // NSControl does not retain its target, so the mounted view owns it.
    _target: Retained<Target>,
    slot: Weak<Slot>,
    geometry: Option<Geometry>,
    presented: bool,
}

impl Mounted {
    fn new(
        window: &WeakNativeWindow,
        candidate: &Candidate,
        blocked: &Rc<Cell<bool>>,
    ) -> GuiResult<Option<Self>> {
        let Some(owner) = window.upgrade() else {
            return Ok(None);
        };
        let Some(mtm) = MainThreadMarker::new() else {
            return Err(io::Error::other("AppKit switches require the main thread").into());
        };
        let RawWindowHandle::AppKit(handle) = owner.window_handle()?.as_raw() else {
            return Ok(None);
        };
        // SAFETY: Retain winit's view on its AppKit thread while the window is
        // alive. The host removes its switches before the window state drops.
        let Some(root) = (unsafe { Retained::retain(handle.ns_view.cast::<NSView>().as_ptr()) })
        else {
            return Ok(None);
        };

        // SAFETY: Initialize the declared ivars before NSObject's initializer,
        // on the main thread required by this subclass and its action.
        let target: Retained<Target> = unsafe {
            msg_send![
                super(Target::alloc(mtm).set_ivars(Action {
                    slot: Rc::downgrade(&candidate.slot),
                    window: window.clone(),
                })),
                init
            ]
        };
        let control = NSSwitch::new(mtm);
        // SAFETY: The target is retained by this mounted view for as long as
        // the control exists, and the selector matches `Target::toggled`.
        unsafe {
            control.setTarget(Some(&target));
            control.setAction(Some(sel!(toggleRetainedSwitch:)));
        }
        control.setRefusesFirstResponder(true);
        control.setAccessibilityElement(false);

        // SAFETY: Initialize the declared ivars before NSView's initializer,
        // on the main thread required by this subclass.
        let clip: Retained<Clip> = unsafe {
            msg_send![
                super(Clip::alloc(mtm).set_ivars(blocked.clone())),
                initWithFrame: NSRect::ZERO
            ]
        };
        // The container clips the control to the toggle's visible area. Views
        // linked against macOS 14 and later no longer clip their subviews by
        // default, while earlier systems always clip and may not answer this
        // selector, so it is only sent where it exists.
        if clip.respondsToSelector(sel!(setClipsToBounds:)) {
            clip.setClipsToBounds(true);
        }
        clip.setAccessibilityElement(false);
        clip.addSubview(&control);
        scrollers::add_content_view(&root, &clip);
        candidate.slot.set_mounted(true);

        Ok(Some(Self {
            root,
            clip,
            control,
            _target: target,
            slot: Rc::downgrade(&candidate.slot),
            geometry: None,
            presented: false,
        }))
    }

    fn configure(&mut self, geometry: Geometry) {
        if self.geometry != Some(geometry) {
            let mut visible = geometry.track;
            if !visible.intersect(geometry.viewport) {
                visible = Rect::default();
            }
            self.clip.setFrame(frame_in(&self.root, visible));

            // The retained track already reserves the native size. Centering
            // keeps the control aligned if the two ever differ, for example
            // when the theme was built before AppKit could be queried.
            let native = self.control.intrinsicContentSize();
            let track = geometry.track;
            self.control.setFrame(NSRect::new(
                NSPoint::new(
                    f64::from(track.left - visible.left)
                        + (f64::from(track.width()) - native.width) * 0.5,
                    f64::from(track.top - visible.top)
                        + (f64::from(track.height()) - native.height) * 0.5,
                ),
                native,
            ));
            self.geometry = Some(geometry);
        }

        // Compared every frame rather than only on geometry changes: the
        // application may refuse a native click and restore the old value.
        // A pending activation is newer than this geometry, so it is kept.
        let pending = self
            .slot
            .upgrade()
            .is_some_and(|slot| slot.has_activation());
        let wanted = if geometry.on {
            NSControlStateValueOn
        } else {
            NSControlStateValueOff
        };
        if !pending && self.control.state() != wanted {
            self.control.setState(wanted);
        }
    }
}

impl Drop for Mounted {
    fn drop(&mut self) {
        // SAFETY: Clearing the weak target before releasing it guarantees no
        // later action can reach a deallocated object.
        unsafe { self.control.setTarget(None) };
        self.clip.removeFromSuperview();
        if let Some(slot) = self.slot.upgrade() {
            slot.set_mounted(false);
        }
    }
}
