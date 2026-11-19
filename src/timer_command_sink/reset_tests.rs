//! Windowless reset-completion lifetime and reentrant-wake regressions.
//!
//! Observers poll the real completion from its wake callback. A nonblocking
//! lock probe turns an incorrectly locked callback into a bounded test failure
//! rather than hanging the test runner; no executor or native window is needed.

use crate::timer_command_sink::ResetRequestCompletion;
use livesplit_core::event;
use std::{
    future::Future,
    pin::Pin,
    sync::{Arc, Mutex, mpsc},
    task::{Context, Poll, Wake, Waker},
};

struct ReentrantWake<F>(F);

impl<F: Fn() + Send + Sync> Wake for ReentrantWake<F> {
    #[track_caller]
    fn wake(self: Arc<Self>) {
        (self.0)();
    }
}

#[track_caller]
fn poll(
    result: &mut (impl Future<Output = event::Result> + Unpin),
    waker: &Waker,
) -> Poll<event::Result> {
    Pin::new(result).poll(&mut Context::from_waker(waker))
}

#[track_caller]
fn observe_wake<F: Future<Output = event::Result> + Unpin + Send + 'static>(
    completion: &ResetRequestCompletion,
    result: &Arc<Mutex<F>>,
) -> mpsc::Receiver<Option<Poll<event::Result>>> {
    let (observed, receiver) = mpsc::channel();
    // The waker must not keep either endpoint alive. In particular, dropping
    // the last response is one of the ways this very callback gets invoked.
    let responses = Arc::downgrade(&completion.0);
    let waiter = Arc::downgrade(result);
    let waker = Waker::from(Arc::new(ReentrantWake(move || {
        // Probe before reentering so a regression reports a failed assertion
        // instead of hanging the test runner on the response lock.
        if responses
            .upgrade()
            .is_some_and(|state| state.try_lock().is_err())
        {
            observed.send(None).unwrap();
            return;
        }

        let waiter = waiter.upgrade().unwrap();
        let ready = poll(&mut *waiter.try_lock().unwrap(), Waker::noop());
        observed.send(Some(ready)).unwrap();
    })));
    assert!(poll(&mut *result.lock().unwrap(), &waker).is_pending());
    receiver
}

#[test]
fn reset_completion_releases_its_lock_before_waking_the_waiter() {
    let (completion, result) = ResetRequestCompletion::pair();
    let result = Arc::new(Mutex::new(result));
    let observed = observe_wake(&completion, &result);
    completion.complete(Ok(event::Event::Reset));

    assert_eq!(
        observed.try_recv().unwrap(),
        Some(Poll::Ready(Ok(event::Event::Reset)))
    );

    assert!(observed.try_recv().is_err());
}

#[test]
fn reset_completion_notifies_the_latest_waiter() {
    let (completion, result) = ResetRequestCompletion::pair();
    let result = Arc::new(Mutex::new(result));
    let previous = observe_wake(&completion, &result);
    let current = observe_wake(&completion, &result);
    completion.complete(Err(event::Error::Busy));

    assert!(previous.try_recv().is_err());

    assert_eq!(
        current.try_recv().unwrap(),
        Some(Poll::Ready(Err(event::Error::Busy)))
    );
}

#[test]
fn reset_completion_keeps_the_first_result_before_and_after_polling() {
    let (completion, mut result) = ResetRequestCompletion::pair();
    let retained = completion.clone();
    completion.complete(Ok(event::Event::Reset));
    retained.complete(Err(event::Error::Busy));

    assert_eq!(
        poll(&mut result, Waker::noop()),
        Poll::Ready(Ok(event::Event::Reset))
    );

    // A dialog response and owner teardown can both retain a completion. Once
    // delivered, a later completion must not resurrect or replace its outcome.
    retained.complete(Err(event::Error::Unsupported));

    assert_eq!(
        poll(&mut result, Waker::noop()),
        Poll::Ready(Ok(event::Event::Reset))
    );
}

#[test]
fn only_dropping_the_last_unanswered_response_wakes_the_caller() {
    let (completion, result) = ResetRequestCompletion::pair();
    let result = Arc::new(Mutex::new(result));
    let alternate = completion.clone();
    let observed = observe_wake(&completion, &result);

    drop(completion);
    assert!(observed.try_recv().is_err());
    drop(alternate);
    assert_eq!(
        observed.try_recv().unwrap(),
        Some(Poll::Ready(Err(event::Error::RunnerDecidedAgainstReset)))
    );
    assert!(observed.try_recv().is_err());
}
