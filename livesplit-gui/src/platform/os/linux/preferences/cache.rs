//! Coalesced, instance-owned publication from a portal worker to the UI thread.
//!
//! This cache performs no I/O and chooses no palette. A single short lock protects
//! snapshots; the dirty flag makes unchanged UI scans lock-free. Release the lock
//! before waking, and close publication before cancelling the subscription.

use crate::{
    appearance::theme::{Contrast, Motion},
    host::wake::WakeHandle,
    platform::os::linux::preferences::DEFAULT_MOTION,
};
use std::sync::{
    Mutex,
    atomic::{AtomicBool, Ordering},
};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct Observation {
    pub(crate) motion: Option<Motion>,
    pub(crate) contrast: Option<Contrast>,
}

#[derive(Clone, Copy, Eq, PartialEq)]
struct Values {
    motion: Motion,
    contrast: Contrast,
}

pub(crate) struct Cache {
    // None closes this publication endpoint. The worker can hold an Arc without
    // retaining the UI owner, native windows or an application object.
    values: Mutex<Option<Values>>,
    dirty: AtomicBool,
    wake: WakeHandle,
}

impl Cache {
    pub(crate) fn new(wake: WakeHandle) -> Self {
        Self {
            values: Mutex::new(Some(Values {
                motion: DEFAULT_MOTION,
                contrast: Contrast::Standard,
            })),
            dirty: AtomicBool::new(false),
            wake,
        }
    }

    pub(crate) fn visual(&self) -> (Option<Motion>, Option<Contrast>) {
        let values = self
            .values
            .lock()
            .expect("preference publication must not unwind while locked");
        values.map_or((None, None), |values| {
            (Some(values.motion), Some(values.contrast))
        })
    }

    pub(crate) fn publish(&self, observation: Observation) {
        let wake = {
            let mut guard = self
                .values
                .lock()
                .expect("preference publication must not unwind while locked");
            let Some(values) = guard.as_mut() else {
                return;
            };
            let previous = *values;

            if let Some(motion) = observation.motion {
                values.motion = motion;
            }

            if let Some(contrast) = observation.contrast {
                values.contrast = contrast;
            }

            if *values == previous {
                return;
            }

            // Publish values before the notification. Racing UI reads can see
            // the latest complete snapshot, and another change re-arms the flag.
            !self.dirty.swap(true, Ordering::AcqRel)
        };

        if wake {
            self.wake.wake();
        }
    }

    pub(crate) fn take_changed(&self) -> bool {
        self.dirty.swap(false, Ordering::AcqRel)
    }

    pub(crate) fn close(&self) {
        *self
            .values
            .lock()
            .expect("preference publication must not unwind while locked") = None;
        self.dirty.store(false, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use crate::{host::wake::WakeHandle, platform::os::linux::preferences::cache::*};
    use std::sync::{Arc, OnceLock, Weak, mpsc};

    #[test]
    fn publication_unlocks_before_waking_coalesces_and_keeps_independent_failures() {
        let slot = Arc::new(OnceLock::<Weak<Cache>>::new());
        let read = slot.clone();
        let (send, received) = mpsc::channel();
        let cache = Arc::new(Cache::new(WakeHandle::from_callback(move || {
            send.send(read.get().unwrap().upgrade().unwrap().visual())
                .unwrap();
        })));
        assert!(slot.set(Arc::downgrade(&cache)).is_ok());
        assert!(!cache.take_changed());
        cache.publish(Observation::default());
        assert!(received.try_recv().is_err());
        cache.publish(Observation {
            motion: Some(Motion::Reduced),
            contrast: None,
        });

        assert_eq!(
            received.try_recv().unwrap(),
            (Some(Motion::Reduced), Some(Contrast::Standard))
        );

        cache.publish(Observation {
            motion: None,
            contrast: Some(Contrast::Increased),
        });
        assert!(received.try_recv().is_err());
        assert!(cache.take_changed());
        assert!(!cache.take_changed());

        assert_eq!(
            cache.visual(),
            (Some(Motion::Reduced), Some(Contrast::Increased))
        );

        cache.publish(Observation {
            motion: Some(Motion::Full),
            contrast: None,
        });

        assert_eq!(
            received.try_recv().unwrap(),
            (Some(Motion::Full), Some(Contrast::Increased))
        );

        cache.close();
        cache.publish(Observation {
            motion: Some(Motion::Reduced),
            contrast: Some(Contrast::Standard),
        });
        assert!(!cache.take_changed());
        assert!(received.try_recv().is_err());
    }
}
