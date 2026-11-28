//! AppKit scrolling for retained content. One local monitor for the whole
//! application routes original wheel events to the selected native scroll
//! view (see `routing` for which one). It is shared because a gesture belongs
//! to the region it started in even when its later events report another
//! window, which happens when the pointer moves between windows mid-gesture;
//! a per-window monitor filtering by window number would lose those tails and
//! leave the region's elastic scrolling unfinished. Each window's host owns
//! its regions. AppKit owns scrollbar visibility, tracking and scrolling;
//! retained content follows the native clip origin. Callbacks request paint
//! through a weak window owner. A window behind a modal dialog starts no gestures, so
//! its wheel events reach winit, where the runner's modal guard handles them
//! like every other input.

use crate::{
    GuiResult,
    graphics::{Point, Rect},
    host::scroll::{NativeScrollbars, Region as ScrollRegion, RegionHost},
    platform::{
        backend::{NativeWindow, WeakNativeWindow},
        controls::scroll_regions::routing::{Phase, Route, Router, Sample},
        os::macos::{
            scrollers,
            view::{flipped_document, frame_in},
        },
        windowing::NativeWindowOps,
    },
};
use block2::RcBlock;
use objc2::{
    MainThreadMarker, MainThreadOnly, Message,
    rc::{Retained, Weak as ObjcWeak},
    runtime::{AnyObject, ProtocolObject},
};
use objc2_app_kit::{
    NSAccessibility, NSClipView, NSEvent, NSEventMask, NSEventPhase, NSScrollElasticity,
    NSScrollView, NSScrollerStyle, NSView, NSViewBoundsDidChangeNotification,
};
use objc2_foundation::{NSNotificationCenter, NSObjectProtocol, NSPoint, NSRect, NSSize};
use std::{
    cell::{Cell, OnceCell, RefCell},
    io,
    ptr::{self, NonNull},
    rc::{Rc, Weak},
};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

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
    window: WeakNativeWindow,
    // The AppKit window number, known once the first region registers.
    number: Cell<Option<isize>>,
    regions: RefCell<Vec<Weak<Surface>>>,
    // Set while a modal dialog blocks this window. The monitor runs before
    // winit sees the event, so it must apply the runner's modal policy itself.
    blocked: Rc<Cell<bool>>,
}

/// A region as the router knows it: by identity, without keeping it alive.
#[derive(Clone)]
struct Target(Weak<Surface>);

impl PartialEq for Target {
    fn eq(&self, other: &Self) -> bool {
        Weak::ptr_eq(&self.0, &other.0)
    }
}

impl RegionHost for Host {
    fn register(&self, depth: usize) -> GuiResult<Option<Box<dyn ScrollRegion>>> {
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

        let region = Region::new(mtm, root, window.downgrade(), depth, self.0.blocked.clone());
        let mut regions = self.0.regions.borrow_mut();
        regions.retain(|entry| entry.strong_count() != 0);
        regions.push(Rc::downgrade(&region.surface));
        Ok(Some(Box::new(region)))
    }
}

impl Host {
    pub(crate) fn new(input: &Input, window: &NativeWindow) -> Self {
        Self(Rc::new(Owner {
            input: input.0.clone(),
            window: window.downgrade(),
            number: Cell::new(None),
            regions: RefCell::default(),
            blocked: Rc::default(),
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

#[derive(Clone, Copy, PartialEq)]
struct Geometry {
    frame: Rect,
    viewport: Rect,
    extent: (f32, f32),
}

impl Geometry {
    fn overflow(self) -> (bool, bool) {
        (
            self.extent.0 > self.viewport.width(),
            self.extent.1 > self.viewport.height(),
        )
    }

    fn document_size(self) -> NSSize {
        NSSize::new(
            f64::from(self.extent.0.max(self.viewport.width())),
            f64::from(self.extent.1.max(self.viewport.height())),
        )
    }
}

struct Surface {
    root: Retained<NSView>,
    container: Retained<scrollers::Clip>,
    scroll: Retained<NSScrollView>,
    clip: Retained<NSClipView>,
    document: Retained<NSView>,
    geometry: Cell<Option<Geometry>>,
    metrics: Cell<Option<(NSScrollerStyle, NativeScrollbars)>>,
    visible: Cell<Rect>,
    depth: usize,
}

impl Surface {
    fn place(&self, frame: Rect) {
        let mut visible = self.visible.get();
        if !visible.intersect(frame) {
            self.container.setHidden(true);
            return;
        }
        self.container.setFrame(frame_in(&self.root, visible));
        // Clip the native surface instead of resizing it to the intersection.
        // Otherwise a partially obscured child acquires a different thumb and
        // scroll range whenever its parent scrolls.
        self.scroll.setFrame(NSRect::new(
            NSPoint::new(
                f64::from(frame.left - visible.left),
                f64::from(frame.top - visible.top),
            ),
            NSSize::new(f64::from(frame.width()), f64::from(frame.height())),
        ));
        self.container.setHidden(false);
    }

    fn accepts(&self, position: NSPoint, dx: f64, dy: f64) -> bool {
        let Some(geometry) = self.geometry.get() else {
            return false;
        };
        let (horizontal, vertical) = geometry.overflow();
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

struct Region {
    surface: Rc<Surface>,
    center: Retained<NSNotificationCenter>,
    observer: Retained<ProtocolObject<dyn NSObjectProtocol>>,
}

impl Region {
    fn new(
        mtm: MainThreadMarker,
        root: Retained<NSView>,
        window: WeakNativeWindow,
        depth: usize,
        blocked: Rc<Cell<bool>>,
    ) -> Self {
        let container = scrollers::Clip::mount(&root, depth, blocked);
        let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), NSRect::ZERO);
        scroll.setDrawsBackground(false);
        // Leave the style to AppKit so a preference or input-device change
        // retiles this same view. Only overflowing axes get a native bar.
        scroll.setAutohidesScrollers(true);
        scroll.setAccessibilityElement(false);
        let document = flipped_document(mtm);
        scroll.setDocumentView(Some(&document));
        let clip = scroll.contentView();
        clip.setPostsBoundsChangedNotifications(true);
        let observed = ObjcWeak::<NSClipView>::new(&clip);
        let last = Cell::new(clip.bounds());
        let handler = RcBlock::new(move |_| {
            if let Some(clip) = observed.load() {
                // Style changes can resize the clip without moving its origin.
                let bounds = clip.bounds();
                if last.replace(bounds) != bounds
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
        container.addSubview(&scroll);
        Self {
            surface: Rc::new(Surface {
                root,
                container,
                scroll,
                clip,
                document,
                depth,
                geometry: Cell::new(None),
                metrics: Cell::new(None),
                visible: Cell::new(Rect::new_empty()),
            }),
            center,
            observer,
        }
    }
}

impl ScrollRegion for Region {
    fn scrollbars(&self) -> NativeScrollbars {
        let surface = &self.surface;
        let style = surface.scroll.scrollerStyle();
        if let Some((old, metrics)) = surface.metrics.get()
            && old == style
        {
            return metrics;
        }
        let metrics = scrollers::metrics(style, surface.scroll.mtm());
        surface.metrics.set(Some((style, metrics)));
        metrics
    }

    fn configure(&self, frame: Rect, viewport: Rect, extent: (f32, f32)) {
        let surface = &self.surface;
        let next = Geometry {
            frame,
            viewport,
            extent,
        };
        let previous = surface.geometry.replace(Some(next));
        if previous == Some(next) {
            return;
        }

        // A region sliding through its parent's viewport only changes frame.
        // Retain its scrollers and document throughout that gesture.
        if previous.is_none_or(|old| old.frame != frame) {
            surface.place(frame);
        }
        let (horizontal, vertical) = next.overflow();
        let previous_overflow = previous.map(Geometry::overflow);
        if previous_overflow.is_none_or(|(old, _)| old != horizontal) {
            surface.scroll.setHasHorizontalScroller(horizontal);
            surface
                .scroll
                .setHorizontalScrollElasticity(elasticity(horizontal));
        }
        if previous_overflow.is_none_or(|(_, old)| old != vertical) {
            surface.scroll.setHasVerticalScroller(vertical);
            surface
                .scroll
                .setVerticalScrollElasticity(elasticity(vertical));
        }
        let size = next.document_size();
        if previous.is_none_or(|old| old.document_size() != size) {
            surface.document.setFrameSize(size);
        }
    }

    fn set_clip(&self, visible: Rect) {
        if self.surface.visible.replace(visible) != visible
            && let Some(geometry) = self.surface.geometry.get()
        {
            self.surface.place(geometry.frame);
        }
    }

    fn offset(&self) -> Point {
        let origin = self.surface.clip.bounds().origin;
        Point::new(origin.x as f32, origin.y as f32)
    }

    fn move_to(&self, offset: Point) {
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
        self.surface.container.removeFromSuperview();
    }
}
