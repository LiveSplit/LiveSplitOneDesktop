//! Linux appearance observation through the read-only desktop Settings portal.
//!
//! One cancellable subscription uses the application's existing executor. Native
//! I/O never runs on the UI thread; timing fallbacks remain shared with portable
//! backends. This module owns subscription lifetime, not theme selection or UI.

mod cache;
mod portal;

pub(crate) use crate::platform::os::portable::preferences::{
    ClickPreferences, DEFAULT_CLICKS, DEFAULT_MOTION, DEFAULT_TOOLTIP_DELAY, WindowObserver,
    caret_blink, caret_width, clicks, tooltip_delay,
};
use crate::{
    BackgroundExecutor, BackgroundTask, diagnostics,
    host::wake::WakeHandle,
    platform::{
        backend::NativeWindow, desktop::preferences::Visual, os::linux::preferences::cache::Cache,
    },
};
use std::sync::Arc;
use tokio::sync::mpsc::{self, error::TrySendError};

// Focus/resume requests ask for the same snapshot. One pending invalidation is
// enough even if native focus bounces repeatedly while a portal call is pending.
const REFRESH_QUEUE_CAPACITY: usize = 1;

struct Subscription {
    task: BackgroundTask<()>,
    refresh: mpsc::Sender<()>,
}

pub(crate) struct Changes {
    // Cancel the subscription before releasing its executor/cache. A native
    // callback can retain only owned data and the originating loop's wake handle.
    subscription: Option<Subscription>,
    executor: Option<BackgroundExecutor>,
    cache: Arc<Cache>,
}

impl Changes {
    pub(crate) fn new(wake: WakeHandle) -> Self {
        Self {
            subscription: None,
            executor: None,
            cache: Arc::new(Cache::new(wake)),
        }
    }

    pub(crate) fn start(&mut self, executor: BackgroundExecutor) {
        self.executor = Some(executor);
        self.refresh(true);
    }

    pub(crate) fn refresh(&mut self, force: bool) {
        if let Some(result) = self
            .subscription
            .as_mut()
            .and_then(|subscription| subscription.task.take_result())
        {
            self.subscription = None;

            if let Err(error) = result {
                diagnostics::report(format_args!(
                    "Linux preference subscription failed: {error}"
                ));
            }
        }

        if !force {
            return;
        }

        if let Some(subscription) = &self.subscription {
            match subscription.refresh.try_send(()) {
                Ok(()) | Err(TrySendError::Full(())) => return,
                Err(TrySendError::Closed(())) => {
                    diagnostics::report(format_args!(
                        "Linux preference subscription closed before refresh"
                    ));
                    self.subscription = None;
                }
            }
        }

        if let Some(executor) = &self.executor {
            let cache = self.cache.clone();
            let (refresh, requests) = mpsc::channel(REFRESH_QUEUE_CAPACITY);
            let task = executor.spawn(async move {
                if let Err(error) = portal::watch(&cache, requests).await {
                    // A lost bus can no longer vouch for the previous theme.
                    // A later focus/resume retries the subscription.
                    cache.clear_color_scheme();
                    diagnostics::report(format_args!(
                        "Cannot observe Linux appearance preferences: {error}"
                    ));
                }
            });
            self.subscription = Some(Subscription { task, refresh });
        }
    }

    pub(crate) fn take_changed(&self) -> bool {
        self.cache.take_changed()
    }

    pub(crate) fn visual(&self) -> Visual {
        self.cache.visual()
    }

    pub(crate) fn observe_window(&self, _window: NativeWindow) -> Option<WindowObserver> {
        // The session-bus subscription covers the desktop independently of native
        // window lifetime and display protocol. No hidden observer window is used.
        None
    }
}

impl Drop for Changes {
    fn drop(&mut self) {
        // Reject future publications before aborting the task. A wake already in
        // flight is harmless: it targets this event loop, never a later runtime.
        self.cache.close();
    }
}
