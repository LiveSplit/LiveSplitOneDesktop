//! Instance-owned AppKit notification registration and coalesced invalidation.
//!
//! Notifications may arrive on the posting thread. The retained native block
//! owns only an atomic state and the originating event-loop wake handle; it never
//! queries AppKit or borrows UI state. Close publication before unregistering so
//! an in-flight callback cannot revive preferences after runtime teardown.

use crate::{
    BackgroundExecutor,
    host::wake::WakeHandle,
    platform::{backend::NativeWindow, desktop::preferences::Visual, os::macos::preferences},
};
use block2::RcBlock;
use objc2::{rc::Retained, runtime::ProtocolObject};
use objc2_app_kit::{NSWorkspace, NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification};
use objc2_foundation::{NSNotificationCenter, NSObjectProtocol, NSString};
use std::sync::{
    Arc,
    atomic::{AtomicU8, Ordering},
};

#[repr(u8)]
enum State {
    Current,
    Invalidated,
    Closed,
}

struct Pending {
    // One state avoids racing separate dirty/alive flags: neither consuming a
    // notification nor publishing a later one can reopen the Closed endpoint.
    state: AtomicU8,
    wake: WakeHandle,
}

impl Pending {
    fn new(wake: WakeHandle) -> Self {
        Self {
            state: AtomicU8::new(State::Current as u8),
            wake,
        }
    }

    fn invalidate(&self) {
        if self
            .state
            .compare_exchange(
                State::Current as u8,
                State::Invalidated as u8,
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .is_ok()
        {
            // Publish first and hold no borrow/lock across the wake effect. A
            // racing teardown can leave one harmless wake for this old loop,
            // but Closed is terminal and no callback can re-arm the monitor.
            self.wake.wake();
        }
    }

    fn take_changed(&self) -> bool {
        self.state
            .compare_exchange(
                State::Invalidated as u8,
                State::Current as u8,
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .is_ok()
    }

    fn close(&self) {
        self.state.store(State::Closed as u8, Ordering::Release);
    }
}

struct Subscription {
    center: Retained<NSNotificationCenter>,
    token: Retained<ProtocolObject<dyn NSObjectProtocol>>,
}

impl Subscription {
    fn new(center: Retained<NSNotificationCenter>, name: &NSString, pending: Arc<Pending>) -> Self {
        let block = RcBlock::new(move |_notification| pending.invalidate());
        // SAFETY: No object filter or operation queue is supplied. The block
        // captures only Send + Sync Rust state and is safe on any posting
        // thread. The center copies it; the returned token is retained until
        // explicit removal, independently of this temporary RcBlock.
        let token = unsafe {
            center.addObserverForName_object_queue_usingBlock(Some(name), None, None, &block)
        };
        Self { center, token }
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        // SAFETY: This exact token was returned by this retained center. The
        // token stays alive through removal; an already-running copied block
        // retains its own Arc, whose closed state rejects further publication.
        unsafe { self.center.removeObserver(self.token.as_ref()) };
    }
}

pub(crate) struct Changes {
    pending: Arc<Pending>,
    subscription: Option<Subscription>,
}

impl Changes {
    pub(crate) fn new(wake: WakeHandle) -> Self {
        Self {
            pending: Arc::new(Pending::new(wake)),
            subscription: None,
        }
    }

    pub(crate) fn start(&mut self, _executor: BackgroundExecutor) {
        if self.subscription.is_some() {
            return;
        }

        // NSWorkspace posts accessibility display changes on its own center,
        // not NSNotificationCenter.defaultCenter. Register before invalidating
        // the startup snapshot, so a change during setup cannot be missed.
        // https://developer.apple.com/documentation/appkit/nsworkspace/accessibilitydisplayoptionsdidchangenotification
        let center = NSWorkspace::sharedWorkspace().notificationCenter();
        // SAFETY: This immutable exported notification name is supplied by AppKit.
        let name = unsafe { NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification };
        self.subscription = Some(Subscription::new(center, name, self.pending.clone()));
        self.pending.invalidate();
    }

    pub(crate) fn refresh(&mut self, _force: bool) {}

    pub(crate) fn take_changed(&self) -> bool {
        self.pending.take_changed()
    }

    pub(crate) fn visual(&self) -> Visual {
        let (motion, contrast) = preferences::visual();
        // AppKit's preferred body style describes typography. Apple documents
        // its accessibility reading-size slider for a specific list of apps.
        // There is no documented slider value for custom AppKit controls.
        Visual {
            motion,
            contrast,
            ..Visual::default()
        }
    }

    pub(crate) fn observe_window(
        &self,
        _window: NativeWindow,
    ) -> Option<preferences::WindowObserver> {
        // One workspace subscription covers all windows without hidden windows
        // or per-window resources. Existing focus/resume refresh also samples
        // doubleClickInterval, which has no adopted public change notification.
        None
    }
}

impl Drop for Changes {
    fn drop(&mut self) {
        self.pending.close();
        self.subscription = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2::rc::autoreleasepool;
    use objc2_foundation::ns_string;

    use std::{
        sync::{OnceLock, Weak, atomic::AtomicUsize},
        thread,
    };

    #[test]
    fn invalidations_publish_before_waking_and_coalesce_until_consumed() {
        let slot = Arc::new(OnceLock::<Weak<Pending>>::new());
        let observed = slot.clone();
        let wakes = Arc::new(AtomicUsize::new(0));
        let count = wakes.clone();
        let pending = Arc::new(Pending::new(WakeHandle::from_callback(move || {
            let pending = observed.get().unwrap().upgrade().unwrap();

            assert_eq!(
                pending.state.load(Ordering::Acquire),
                State::Invalidated as u8
            );

            count.fetch_add(1, Ordering::Relaxed);
        })));
        slot.set(Arc::downgrade(&pending)).unwrap();
        assert!(!pending.take_changed());
        pending.invalidate();
        pending.invalidate();
        assert_eq!(wakes.load(Ordering::Relaxed), 1);
        assert!(pending.take_changed());
        assert!(!pending.take_changed());
        pending.invalidate();
        assert_eq!(wakes.load(Ordering::Relaxed), 2);
        pending.close();
        pending.invalidate();
        assert!(!pending.take_changed());
        assert_eq!(wakes.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn private_notification_center_releases_callbacks_and_closed_work_stays_inert() {
        let wakes = Arc::new(AtomicUsize::new(0));
        let count = wakes.clone();
        let pending = Arc::new(Pending::new(WakeHandle::from_callback(move || {
            count.fetch_add(1, Ordering::Relaxed);
        })));
        let center = NSNotificationCenter::new();
        let name = ns_string!("LiveSplitGuiPreferenceTest");
        // Drain native temporary ownership before checking that removing the
        // registration releases its captured Arc. This uses no application loop.
        autoreleasepool(|_| {
            let changes = Changes {
                pending: pending.clone(),
                subscription: Some(Subscription::new(center.clone(), name, pending.clone())),
            };

            let posting_center = center.clone();
            thread::spawn(move || {
                autoreleasepool(|_| {
                    let name = ns_string!("LiveSplitGuiPreferenceTest");
                    // SAFETY: No object is supplied; the private center supports
                    // cross-thread posting. The callback captures no UI state.
                    unsafe { posting_center.postNotificationName_object(name, None) };
                })
            })
            .join()
            .unwrap();
            assert!(changes.take_changed());
            assert_eq!(wakes.load(Ordering::Relaxed), 1);
            drop(changes);
        });
        assert_eq!(Arc::strong_count(&pending), 1);
        // SAFETY: The same private center and notification name remain live.
        unsafe { center.postNotificationName_object(name, None) };
        thread::spawn(move || pending.invalidate()).join().unwrap();
        assert_eq!(wakes.load(Ordering::Relaxed), 1);
    }
}
