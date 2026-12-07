//! Coalesced, instance-owned publication from a portal worker to the UI thread.
//!
//! This cache performs no I/O and chooses no palette. A single short lock protects
//! snapshots; the dirty flag makes unchanged UI scans lock-free. Release the lock
//! before waking, and close publication before cancelling the subscription.

use crate::{
    appearance::theme::{Contrast, Motion, TextScale},
    host::wake::WakeHandle,
    platform::{
        desktop::preferences::{ColorScheme, Visual},
        os::linux::preferences::DEFAULT_MOTION,
    },
};
use std::sync::{
    Mutex,
    atomic::{AtomicBool, Ordering},
};

#[derive(Clone, Copy, Eq, PartialEq)]
struct Values {
    color_scheme: ColorScheme,
    motion: Motion,
    contrast: Contrast,
    text_scale: TextScale,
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
                color_scheme: ColorScheme(None),
                motion: DEFAULT_MOTION,
                contrast: Contrast::Standard,
                text_scale: TextScale::DEFAULT,
            })),
            dirty: AtomicBool::new(false),
            wake,
        }
    }

    pub(crate) fn visual(&self) -> Visual {
        let values = self
            .values
            .lock()
            .expect("preference publication must not unwind while locked");
        values.map_or_else(Visual::default, |values| Visual {
            color_scheme: Some(values.color_scheme),
            motion: Some(values.motion),
            contrast: Some(values.contrast),
            text_scale: Some(values.text_scale),
        })
    }

    pub(crate) fn clear_color_scheme(&self) {
        self.publish(Visual {
            color_scheme: Some(ColorScheme(None)),
            ..Visual::default()
        });
    }

    pub(crate) fn publish(&self, observation: Visual) {
        let wake = {
            let mut guard = self
                .values
                .lock()
                .expect("preference publication must not unwind while locked");
            let Some(values) = guard.as_mut() else {
                return;
            };
            let previous = *values;

            if let Some(scheme) = observation.color_scheme {
                values.color_scheme = scheme;
            }

            if let Some(motion) = observation.motion {
                values.motion = motion;
            }

            if let Some(contrast) = observation.contrast {
                values.contrast = contrast;
            }

            if let Some(scale) = observation.text_scale {
                values.text_scale = scale;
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
        cache.publish(Visual::default());
        assert!(received.try_recv().is_err());
        cache.publish(Visual {
            motion: Some(Motion::Reduced),
            contrast: None,
            ..Visual::default()
        });

        assert_eq!(
            received.try_recv().unwrap(),
            Visual {
                motion: Some(Motion::Reduced),
                contrast: Some(Contrast::Standard),
                color_scheme: Some(ColorScheme(None)),
                text_scale: Some(TextScale::DEFAULT)
            }
        );

        cache.publish(Visual {
            motion: None,
            contrast: Some(Contrast::Increased),
            ..Visual::default()
        });
        assert!(received.try_recv().is_err());
        assert!(cache.take_changed());
        assert!(!cache.take_changed());

        assert_eq!(
            cache.visual(),
            Visual {
                motion: Some(Motion::Reduced),
                contrast: Some(Contrast::Increased),
                color_scheme: Some(ColorScheme(None)),
                text_scale: Some(TextScale::DEFAULT)
            }
        );

        cache.publish(Visual {
            motion: Some(Motion::Full),
            contrast: None,
            ..Visual::default()
        });

        assert_eq!(
            received.try_recv().unwrap(),
            Visual {
                motion: Some(Motion::Full),
                contrast: Some(Contrast::Increased),
                color_scheme: Some(ColorScheme(None)),
                text_scale: Some(TextScale::DEFAULT)
            }
        );

        cache.close();
        cache.publish(Visual {
            motion: Some(Motion::Reduced),
            contrast: Some(Contrast::Standard),
            ..Visual::default()
        });
        assert!(!cache.take_changed());
        assert!(received.try_recv().is_err());
    }
}
