//! Ordered delivery for a single therun.gg upload key. Producers serialize
//! timer events and consent changes before calling this queue. The worker owns
//! HTTP polling and never takes a timer or integration lock.

use livesplit_gui::{BackgroundExecutor, BackgroundTask, diagnostics};
use std::{
    collections::VecDeque,
    future::Future,
    pin::Pin,
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};
use tokio::{
    sync::Notify,
    task::{self, AbortHandle, JoinHandle},
    time,
};

/// Two finish/reset pairs can wait behind a slow request. Each file is a
/// complete splits document, possibly with images. Protect accepted files
/// and decline more once full, without making a timer command wait.
pub const MAX_PENDING_STATS: usize = 4;
// Bound how long a single stalled HTTP delivery can delay later updates.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

/// The independent consent setting that authorizes this payload.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Live,
    Stats,
}

type Request = Pin<Box<dyn Future<Output = ()> + Send>>;

#[derive(Default)]
struct State {
    waiting: VecDeque<(Kind, Request)>,
    running: Option<(Kind, AbortHandle)>,
}

/// A wake permit covers the gap between finding an empty queue and awaiting
/// the next notification. The worker only locks this state, never the timer.
#[derive(Default)]
struct Inbox {
    state: Mutex<State>,
    wake: Notify,
}

/// One producer per configured key. Exclusive admission lets the producer
/// check capacity before capturing a potentially large file outside the lock.
pub struct Queue {
    inbox: Arc<Inbox>,
    _worker: BackgroundTask<()>,
}

impl Queue {
    /// Starts the serial worker for this key. An empty queue sleeps until a
    /// producer adds work, without polling the network or waking the UI.
    pub fn new(executor: &BackgroundExecutor) -> Self {
        let inbox = Arc::new(Inbox::default());
        let worker = executor.spawn(inbox.clone().run());
        Self {
            inbox,
            _worker: worker,
        }
    }

    /// A live update contains a complete snapshot. Move its replacement to the
    /// end so a newer event cannot jump ahead of an already accepted file.
    pub fn live(&mut self, request: impl Future<Output = ()> + Send + 'static) {
        let mut state = self.inbox.state();
        state.waiting.retain(|(kind, _)| *kind != Kind::Live);
        state.waiting.push_back((Kind::Live, Box::pin(request)));
        drop(state);
        self.inbox.wake.notify_one();
    }

    /// Check capacity before serializing the whole run. While the producer
    /// builds the file outside the queue lock the worker can only free space.
    pub fn stats<F>(&mut self, prepare: impl FnOnce() -> Option<F>)
    where
        F: Future<Output = ()> + Send + 'static,
    {
        let full = self
            .inbox
            .state()
            .waiting
            .iter()
            .filter(|(kind, _)| *kind == Kind::Stats)
            .count()
            >= MAX_PENDING_STATS;

        if full {
            diagnostics::report(format_args!(
                "therun.gg stats queue is full, skipping this upload"
            ));
            return;
        }

        if let Some(request) = prepare() {
            self.inbox
                .state()
                .waiting
                .push_back((Kind::Stats, Box::pin(request)));
            self.inbox.wake.notify_one();
        }
    }

    /// Discard pending work and cancel any in-flight request for the revoked
    /// feature. A later opt-in accepts only newly captured events. Granting or
    /// revoking the other feature leaves this one's transfers alone.
    pub fn restrict(&mut self, live_tracking: bool, stats_uploading: bool) {
        let allowed = |kind| match kind {
            Kind::Live => live_tracking,
            Kind::Stats => stats_uploading,
        };
        let mut state = self.inbox.state();
        state.waiting.retain(|(queued, _)| allowed(*queued));
        if let Some((_, task)) = state.running.take_if(|(running, _)| !allowed(*running)) {
            task.abort();
        }
    }

    #[cfg(test)]
    #[track_caller]
    pub fn drain_pending_kinds(&self) -> Vec<Kind> {
        self.inbox
            .state()
            .waiting
            .drain(..)
            .map(|(kind, _)| kind)
            .collect()
    }
}

impl Drop for Queue {
    fn drop(&mut self) {
        // Aborting the worker alone would detach the HTTP task it is awaiting.
        // Revoke its handle and clear pending work before dropping the worker.
        self.restrict(false, false);
    }
}

impl Inbox {
    // The producer may already hold the timer and integration locks. Nothing
    // that holds this guard reads the timer, polls HTTP, or awaits a task.
    fn state(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .expect("delivery queue lock should not be poisoned")
    }

    async fn run(self: Arc<Self>) {
        loop {
            self.wake.notified().await;
            while let Some(request) = self.start_next() {
                // Wait even after aborting a delivery, so this worker never
                // polls two requests concurrently. Cancellation is an opt-out.
                if let Err(error) = request.await
                    && !error.is_cancelled()
                {
                    diagnostics::report(format_args!(
                        "therun.gg delivery task stopped unexpectedly"
                    ));
                }
            }
        }
    }

    fn start_next(&self) -> Option<JoinHandle<()>> {
        let mut state = self.state();
        state.running = None;
        let (kind, request) = state.waiting.pop_front()?;

        // Install cancellation under the same lock used for revocation. There
        // is no untracked interval between taking a payload and starting it.
        let task = task::spawn(async move {
            if time::timeout(REQUEST_TIMEOUT, request).await.is_err() {
                diagnostics::report(format_args!("therun.gg request timed out"));
            }
        });
        state.running = Some((kind, task.abort_handle()));
        Some(task)
    }
}
