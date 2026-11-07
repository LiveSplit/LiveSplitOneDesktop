//! AppKit scrolling for retained content. One local monitor for the whole
//! application routes original wheel events to the selected native scroll
//! view (see `routing` for which one). It is shared because a gesture belongs
//! to the region it started in even when its later events report another
//! window, which happens when the pointer moves between windows mid-gesture;
//! a per-window monitor filtering by window number would lose those tails and
//! leave the region's elastic scrolling unfinished. Each window's host owns
//! its regions. Native callbacks publish clip motion and request paint through
//! a weak window owner. A window behind a modal dialog starts no gestures, so
//! its wheel events reach winit, where the runner's modal guard handles them
//! like every other input.

use crate::{
    GuiResult,
    platform::{
        macos::view::flipped_document,
        scroll::routing::{Phase, Route, Router, Sample},
    },
};
use block2::RcBlock;
use objc2::{
    MainThreadMarker, MainThreadOnly, Message, define_class, msg_send,
    rc::{Retained, Weak as ObjcWeak},
    runtime::{AnyObject, ProtocolObject},
};
use objc2_app_kit::{
    NSAccessibility, NSClipView, NSEvent, NSEventMask, NSEventPhase, NSResponder,
    NSScrollElasticity, NSScrollView, NSView, NSViewBoundsDidChangeNotification,
};
use objc2_foundation::{NSNotificationCenter, NSObjectProtocol, NSPoint, NSRect, NSSize};
use skia_safe::{Contains, Point, Rect};
use std::{
    cell::{Cell, OnceCell, RefCell},
    io,
    ptr::{self, NonNull},
    rc::{Rc, Weak},
};
use winit::{
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
    window::Window,
};

pub(crate) const SUPPORTED: bool = true;

/// The application's native wheel input, shared by every window's host. The
/// runner owns one; hosts keep it alive while they exist, and the monitor is
/// removed when the last of them is gone.
#[derive(Clone)]
pub(crate) struct Input(Rc<Shared>);

impl Input {
    pub(crate) fn new() -> Self {
        Self(Rc::default())
    }
}

#[derive(Default)]
struct Shared {
    // Installed with the first region, on the AppKit thread.
    monitor: OnceCell<Monitor>,
    // Weak, so a closed window's host goes away with it.
    windows: RefCell<Vec<Weak<Owner>>>,
    router: RefCell<Router<Target, Retained<NSEvent>>>,
}

#[derive(Clone)]
pub(crate) struct Host(Rc<Owner>);

struct Owner {
    input: Rc<Shared>,
    window: Weak<dyn Window>,
    // The AppKit window number, known once the first region registers.
    number: Cell<Option<isize>>,
    regions: RefCell<Vec<Weak<Surface>>>,
    // Set while a modal dialog blocks this window. The monitor runs before
    // winit sees the event, so it must apply the runner's modal policy itself.
    blocked: Cell<bool>,
}

/// A region as the router knows it: by identity, without keeping it alive.
#[derive(Clone)]
struct Target(Weak<Surface>);

impl PartialEq for Target {
    fn eq(&self, other: &Self) -> bool {
        Weak::ptr_eq(&self.0, &other.0)
    }
}

impl Host {
    pub(crate) fn new(input: &Input, window: &Rc<dyn Window>) -> Self {
        Self(Rc::new(Owner {
            input: input.0.clone(),
            window: Rc::downgrade(window),
            number: Cell::new(None),
            regions: RefCell::default(),
            blocked: Cell::new(false),
        }))
    }

    /// Whether a modal dialog blocks this window's input. A blocked window
    /// starts no gestures, so its wheel events reach winit. Blocking also
    /// drops any gesture in progress, which may belong to this window.
    pub(crate) fn set_input_blocked(&self, blocked: bool) {
        if self.0.blocked.replace(blocked) != blocked && blocked {
            self.0.input.router.borrow_mut().reset();
        }
    }

    pub(crate) fn register(&self, depth: usize) -> GuiResult<Option<Region>> {
        let Some(window) = self.0.window.upgrade() else {
            return Ok(None);
        };
        let Some(mtm) = MainThreadMarker::new() else {
            return Err(io::Error::other("AppKit scrolling requires the main thread").into());
        };
        let RawWindowHandle::AppKit(handle) = window.window_handle()?.as_raw() else {
            return Ok(None);
        };
        // SAFETY: The retained winit owner supplies the view on its AppKit
        // thread. The region detaches before releasing its retained view.
        let root = unsafe { Retained::retain(handle.ns_view.cast::<NSView>().as_ptr()) }
            .ok_or_else(|| io::Error::other("could not retain the scroll region's AppKit view"))?;
        let Some(native_window) = root.window() else {
            return Ok(None);
        };
        let input = &self.0.input;
        if input.monitor.get().is_none() {
            let monitor = Monitor::new(Rc::downgrade(input))?;
            if input.monitor.set(monitor).is_err() {
                return Err(io::Error::other(
                    "AppKit scroll monitor was installed during registration",
                )
                .into());
            }
        }
        if self
            .0
            .number
            .replace(Some(native_window.windowNumber()))
            .is_none()
        {
            let mut windows = input.windows.borrow_mut();
            windows.retain(|entry| entry.strong_count() != 0);
            windows.push(Rc::downgrade(&self.0));
        }

        let region = Region::new(mtm, root, Rc::downgrade(&window), depth);
        let mut regions = self.0.regions.borrow_mut();
        regions.retain(|entry| entry.strong_count() != 0);
        regions.push(Rc::downgrade(&region.surface));
        Ok(Some(region))
    }
}

impl Owner {
    /// The deepest region under `position` that can scroll for these deltas.
    fn hit(&self, position: NSPoint, dx: f64, dy: f64) -> Option<Target> {
        self.regions
            .borrow()
            .iter()
            .filter_map(Weak::upgrade)
            .filter(|surface| surface.accepts(position, dx, dy))
            .max_by_key(|surface| surface.depth)
            .map(|surface| Target(Rc::downgrade(&surface)))
    }
}

impl Shared {
    /// The host of the event's window, unless a modal dialog blocks it. Only
    /// that window's regions can take a new gesture or a plain wheel event.
    fn window(&self, number: isize) -> Option<Rc<Owner>> {
        self.windows
            .borrow()
            .iter()
            .filter_map(Weak::upgrade)
            .find(|owner| owner.number.get() == Some(number) && !owner.blocked.get())
    }

    /// Whether the event belongs to a region (delivered or held for one).
    fn route(&self, event: &NSEvent) -> bool {
        let sample = Sample {
            phase: phase(event),
            dx: event.scrollingDeltaX().abs(),
            dy: event.scrollingDeltaY().abs(),
        };
        let position = event.locationInWindow();
        let window = self.window(event.windowNumber());
        let route = self
            .router
            .borrow_mut()
            .route(event.retain(), sample, |dx, dy| {
                window.as_ref()?.hit(position, dx, dy)
            });

        // The native calls below can synchronously publish a new origin, so
        // no router or registry borrow is held across them.
        match route {
            Route::Pass => false,
            Route::Hold => true,
            Route::Deliver(target) => {
                deliver(&target, event);
                true
            }
            Route::Flush(target) => {
                let held = self.router.borrow_mut().take_held().collect::<Vec<_>>();
                for event in &held {
                    deliver(&target, event);
                }
                true
            }
        }
    }
}

/// A tail for a retired region is consumed so it cannot scroll another one.
fn deliver(target: &Target, event: &NSEvent) {
    if let Some(surface) = target.0.upgrade() {
        surface.scroll.scrollWheel(event);
    }
}

fn phase(event: &NSEvent) -> Phase {
    let phase = event.phase();
    let momentum = event.momentumPhase();
    if phase.is_empty() && momentum.is_empty() {
        Phase::Unphased
    } else if phase.contains(NSEventPhase::MayBegin) {
        Phase::Touch
    } else if phase.contains(NSEventPhase::Began) {
        Phase::Begin
    } else if phase.contains(NSEventPhase::Cancelled)
        || momentum.intersects(NSEventPhase::Ended | NSEventPhase::Cancelled)
    {
        Phase::End
    } else if phase.contains(NSEventPhase::Ended) {
        Phase::Lift
    } else if !momentum.is_empty() {
        Phase::Momentum
    } else {
        Phase::Continue
    }
}

struct Monitor(Retained<AnyObject>);

impl Monitor {
    fn new(input: Weak<Shared>) -> GuiResult<Self> {
        let handler = RcBlock::new(move |raw: NonNull<NSEvent>| {
            // SAFETY: AppKit keeps this event alive through local dispatch.
            let event = unsafe { raw.as_ref() };
            if input.upgrade().is_some_and(|input| input.route(event)) {
                ptr::null_mut()
            } else {
                raw.as_ptr()
            }
        });
        // SAFETY: The local AppKit monitor runs on the main thread, copies
        // this block and receives only wheel events. The shared input
        // removes it when dropped.
        unsafe {
            NSEvent::addLocalMonitorForEventsMatchingMask_handler(
                NSEventMask::ScrollWheel,
                &handler,
            )
        }
        .map(Self)
        .ok_or_else(|| io::Error::other("could not register an AppKit scroll monitor").into())
    }
}

impl Drop for Monitor {
    fn drop(&mut self) {
        // SAFETY: This is the original monitor token on its owning thread.
        unsafe { NSEvent::removeMonitor(&self.0) };
    }
}

define_class!(
    #[unsafe(super(NSScrollView, NSView, NSResponder))]
    #[thread_kind = MainThreadOnly]
    #[name = "LiveSplitGuiRetainedScrollView"]
    struct Scroll;

    // SAFETY: NSScrollView supplies the inherited protocol.
    unsafe impl NSObjectProtocol for Scroll {}

    impl Scroll {
        #[unsafe(method_id(hitTest:))]
        fn hit_test(&self, _: NSPoint) -> Option<Retained<NSView>> {
            // Only the monitor delivers wheel events. Pointer hits and
            // focus still target the retained window and its editor.
            None
        }
    }
);

struct Surface {
    root: Retained<NSView>,
    scroll: Retained<Scroll>,
    clip: Retained<NSClipView>,
    document: Retained<NSView>,
    geometry: Cell<Option<(Rect, (f32, f32))>>,
    visible: Cell<Rect>,
    depth: usize,
}

impl Surface {
    fn accepts(&self, position: NSPoint, dx: f64, dy: f64) -> bool {
        let Some((viewport, extent)) = self.geometry.get() else {
            return false;
        };
        let horizontal = extent.0 > viewport.width();
        let vertical = extent.1 > viewport.height();
        let eligible = if dx == 0.0 && dy == 0.0 {
            horizontal || vertical
        } else if dx > dy {
            horizontal
        } else {
            vertical
        };
        if !eligible {
            return false;
        }
        let point = self.root.convertPoint_fromView(position, None);
        let bounds = self.root.bounds();
        let y = if self.root.isFlipped() {
            point.y - bounds.origin.y
        } else {
            bounds.max().y - point.y
        };
        let point = Point::new((point.x - bounds.origin.x) as f32, y as f32);
        self.visible.get().contains(point)
    }
}

pub(crate) struct Region {
    surface: Rc<Surface>,
    center: Retained<NSNotificationCenter>,
    observer: Retained<ProtocolObject<dyn NSObjectProtocol>>,
}

impl Region {
    fn new(
        mtm: MainThreadMarker,
        root: Retained<NSView>,
        window: Weak<dyn Window>,
        depth: usize,
    ) -> Self {
        // SAFETY: Initialize the pass-through subclass on the AppKit thread.
        let scroll: Retained<Scroll> = unsafe {
            msg_send![super(Scroll::alloc(mtm).set_ivars(())), initWithFrame: NSRect::ZERO]
        };
        scroll.setDrawsBackground(false);
        scroll.setHasVerticalScroller(false);
        scroll.setHasHorizontalScroller(false);
        scroll.setAccessibilityElement(false);
        let document = flipped_document(mtm);
        scroll.setDocumentView(Some(&document));
        let clip = scroll.contentView();
        clip.setPostsBoundsChangedNotifications(true);
        let observed = ObjcWeak::<NSClipView>::new(&clip);
        let last = Cell::new(clip.bounds().origin);
        let handler = RcBlock::new(move |_| {
            if let Some(clip) = observed.load() {
                let origin = clip.bounds().origin;
                if last.replace(origin) != origin
                    && let Some(window) = window.upgrade()
                {
                    window.request_redraw();
                }
            }
        });
        let center = NSNotificationCenter::defaultCenter();
        // SAFETY: Observe only this exact clip, which posts synchronously on
        // the owning thread. The callback never takes a widget-tree borrow.
        let observer = unsafe {
            center.addObserverForName_object_queue_usingBlock(
                Some(NSViewBoundsDidChangeNotification),
                Some(&clip),
                None,
                &handler,
            )
        };
        root.addSubview(&scroll);
        Self {
            surface: Rc::new(Surface {
                root,
                scroll,
                clip,
                document,
                depth,
                geometry: Cell::new(None),
                visible: Cell::new(Rect::new_empty()),
            }),
            center,
            observer,
        }
    }

    pub(crate) fn configure(&self, viewport: Rect, extent: (f32, f32)) {
        let surface = &self.surface;
        let next = Some((viewport, extent));
        if surface.geometry.replace(next) == next {
            return;
        }

        let bounds = surface.root.bounds();
        let y = if surface.root.isFlipped() {
            bounds.origin.y + f64::from(viewport.top)
        } else {
            bounds.max().y - f64::from(viewport.bottom)
        };
        let frame = NSRect::new(
            NSPoint::new(bounds.origin.x + f64::from(viewport.left), y),
            NSSize::new(f64::from(viewport.width()), f64::from(viewport.height())),
        );
        surface.scroll.setFrame(frame);
        surface.document.setFrameSize(NSSize::new(
            f64::from(extent.0).max(frame.size.width),
            f64::from(extent.1).max(frame.size.height),
        ));
        surface
            .scroll
            .setHorizontalScrollElasticity(elasticity(extent.0 > viewport.width()));
        surface
            .scroll
            .setVerticalScrollElasticity(elasticity(extent.1 > viewport.height()));
    }

    pub(crate) fn set_clip(&self, visible: Rect) {
        self.surface.visible.set(visible);
    }

    pub(crate) fn offset(&self) -> Point {
        let origin = self.surface.clip.bounds().origin;
        Point::new(origin.x as f32, origin.y as f32)
    }

    pub(crate) fn move_to(&self, offset: Point) {
        let surface = &self.surface;
        if self.offset() != offset {
            surface
                .clip
                .scrollToPoint(NSPoint::new(f64::from(offset.x), f64::from(offset.y)));
            surface.scroll.reflectScrolledClipView(&surface.clip);
        }
    }
}

fn elasticity(overflows: bool) -> NSScrollElasticity {
    if overflows {
        NSScrollElasticity::Allowed
    } else {
        NSScrollElasticity::None
    }
}

impl Drop for Region {
    fn drop(&mut self) {
        // SAFETY: Unregister this exact token before releasing the clip.
        unsafe { self.center.removeObserver(self.observer.as_ref()) };
        self.surface.scroll.removeFromSuperview();
    }
}
