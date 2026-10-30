//! Windowless reset-completion lifetime and reentrant-wake regressions.
//!
//! Observers poll the real completion from its wake callback. A nonblocking
//! lock probe turns an incorrectly locked callback into a bounded test failure
//! rather than hanging the test runner; no executor or native window is needed.

use crate::timer_command_sink::{ResetCompletionState, ResetRequestCompletion};
use livesplit_core::event;
use std::{
    future::Future,
    pin::Pin,
    sync::{Arc, Mutex, Weak, mpsc},
    task::{Context, Poll, Wake, Waker},
};

struct ReentrantWake {
    completion: Weak<Mutex<ResetCompletionState>>,
    observed: mpsc::Sender<Option<Poll<event::Result>>>,
}

impl Wake for ReentrantWake {
    #[track_caller]
    fn wake(self: Arc<Self>) {
        let state = self
            .completion
            .upgrade()
            .expect("the fixture retains the completion until observing its wake");

        // A real executor may immediately poll the future from wake(). Avoid
        // blocking on the regression so the assertion can report the problem.
        if state.try_lock().is_err() {
            self.observed.send(None).unwrap();
            return;
        }

        let mut completion = ResetRequestCompletion(state);
        let result = poll(&mut completion, Waker::noop());
        self.observed.send(Some(result)).unwrap();
    }
}

#[track_caller]
fn poll(completion: &mut ResetRequestCompletion, waker: &Waker) -> Poll<event::Result> {
    Pin::new(completion).poll(&mut Context::from_waker(waker))
}

#[track_caller]
fn observe_wake(
    completion: &mut ResetRequestCompletion,
) -> mpsc::Receiver<Option<Poll<event::Result>>> {
    let (observed, receiver) = mpsc::channel();
    let waker = Waker::from(Arc::new(ReentrantWake {
        completion: Arc::downgrade(&completion.0),
        observed,
    }));
    assert!(poll(completion, &waker).is_pending());
    receiver
}

#[test]
fn reset_completion_releases_its_lock_before_waking_the_waiter() {
    let mut completion = ResetRequestCompletion::default();
    let observed = observe_wake(&mut completion);
    completion.complete(Ok(event::Event::Reset));

    assert_eq!(
        observed.try_recv().unwrap(),
        Some(Poll::Ready(Ok(event::Event::Reset)))
    );

    assert!(observed.try_recv().is_err());
}

#[test]
fn reset_completion_notifies_the_latest_waiter() {
    let mut completion = ResetRequestCompletion::default();
    let previous = observe_wake(&mut completion);
    let current = observe_wake(&mut completion);
    completion.complete(Err(event::Error::Busy));

    assert!(previous.try_recv().is_err());

    assert_eq!(
        current.try_recv().unwrap(),
        Some(Poll::Ready(Err(event::Error::Busy)))
    );
}

#[test]
fn reset_completion_keeps_the_first_result_before_and_after_polling() {
    let mut completion = ResetRequestCompletion::default();
    let mut retained = completion.clone();
    completion.complete(Ok(event::Event::Reset));
    retained.complete(Err(event::Error::Busy));

    assert_eq!(
        poll(&mut completion, Waker::noop()),
        Poll::Ready(Ok(event::Event::Reset))
    );

    // A dialog response and owner teardown can both retain a completion. Once
    // delivered, a later completion must not resurrect or replace its outcome.
    retained.complete(Err(event::Error::Unsupported));

    assert_eq!(
        poll(&mut retained, Waker::noop()),
        Poll::Ready(Ok(event::Event::Reset))
    );
}
