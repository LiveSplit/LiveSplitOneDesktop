//! Deferred-command publication, runtime binding and originating-target tests.
//!
//! Injected wake callbacks observe the real queue without a GUI runtime. Weak
//! references avoid queue/callback cycles; every observer checks lock release
//! before draining, and scoped threads keep all producers within fixture lifetime.

use crate::timer_command_sink::*;
use livesplit_core::{Run, Segment};
use std::{
    sync::{Barrier, atomic::AtomicUsize, mpsc},
    thread,
};

#[track_caller]
fn comparisons(queue: &PendingMainWindowCommandQueue) -> Vec<String> {
    queue
        .drain()
        .map(|command| match command {
            PendingMainWindowCommand::SetComparison(value) => value,
            _ => panic!("the fixture only queues comparison values"),
        })
        .collect()
}

fn observer(queue: &PendingMainWindowCommandQueue) -> (WakeHandle, mpsc::Receiver<Vec<String>>) {
    let weak = Arc::downgrade(&queue.0);
    let (sender, receiver) = mpsc::channel();
    let wake = WakeHandle::from_callback(move || {
        let shared = weak
            .upgrade()
            .expect("the observed queue remains alive during fixture notifications");
        drop(
            shared
                .commands
                .try_lock()
                .expect("publication releases the queue lock before notification"),
        );
        sender
            .send(comparisons(&PendingMainWindowCommandQueue(shared)))
            .expect("the fixture retains its notification receiver");
    });
    (wake, receiver)
}

#[test]
fn startup_commands_are_delivered_in_order_after_binding() {
    let queue = PendingMainWindowCommandQueue::default();
    let producer = queue.clone();
    let (wake, observed) = observer(&queue);
    producer.push(PendingMainWindowCommand::SetComparison("first".into()));
    producer.push(PendingMainWindowCommand::SetComparison("second".into()));
    assert!(matches!(
        observed.try_recv(),
        Err(mpsc::TryRecvError::Empty)
    ));

    queue.bind_wake(wake);
    assert_eq!(observed.try_recv().unwrap(), ["first", "second"]);
    assert!(queue.drain().next().is_none());
}

#[test]
fn published_commands_wake_after_releasing_the_queue_lock() {
    let queue = PendingMainWindowCommandQueue::default();
    let (wake, observed) = observer(&queue);
    queue.bind_wake(wake);
    assert!(matches!(
        observed.try_recv(),
        Err(mpsc::TryRecvError::Empty)
    ));

    queue.push(PendingMainWindowCommand::SetComparison("published".into()));
    assert_eq!(observed.try_recv().unwrap(), ["published"]);
    assert!(queue.drain().next().is_none());
}

#[test]
fn late_producers_keep_their_own_runtime_target() {
    let first = PendingMainWindowCommandQueue::default();
    let late_producer = first.clone();
    let (first_wake, first_observed) = observer(&first);
    first.bind_wake(first_wake);
    let second = PendingMainWindowCommandQueue::default();
    let (second_wake, second_observed) = observer(&second);
    second.bind_wake(second_wake);

    thread::spawn(move || {
        late_producer.push(PendingMainWindowCommand::SetComparison("first".into()));
    })
    .join()
    .unwrap();
    assert_eq!(first_observed.try_recv().unwrap(), ["first"]);
    assert!(matches!(
        second_observed.try_recv(),
        Err(mpsc::TryRecvError::Empty)
    ));

    second.push(PendingMainWindowCommand::SetComparison("second".into()));
    assert_eq!(second_observed.try_recv().unwrap(), ["second"]);
    assert!(matches!(
        first_observed.try_recv(),
        Err(mpsc::TryRecvError::Empty)
    ));
}

#[test]
fn rebinding_cannot_redirect_existing_producers() {
    let queue = PendingMainWindowCommandQueue::default();
    let producer = queue.clone();
    let (original, original_observed) = observer(&queue);
    let (replacement, replacement_observed) = observer(&queue);
    queue.bind_wake(original);
    queue.bind_wake(replacement);

    producer.push(PendingMainWindowCommand::SetComparison("original".into()));
    assert_eq!(original_observed.try_recv().unwrap(), ["original"]);
    assert!(matches!(
        replacement_observed.try_recv(),
        Err(mpsc::TryRecvError::Disconnected)
    ));
}

#[test]
fn racing_binding_and_enqueue_preserve_a_wake() {
    // A bounded set of fresh queues lets both operations compete without sleeps
    // or a timing assertion. Duplicate notifications are allowed to coalesce.
    const RACE_ATTEMPTS: usize = 32;

    for _ in 0..RACE_ATTEMPTS {
        let queue = PendingMainWindowCommandQueue::default();
        let producer = queue.clone();
        let barrier = Arc::new(Barrier::new(2));
        let producer_barrier = barrier.clone();
        let (sender, wakes) = mpsc::channel();
        thread::scope(|scope| {
            scope.spawn(move || {
                producer_barrier.wait();
                producer.push(PendingMainWindowCommand::SetComparison("racing".into()));
            });
            barrier.wait();
            queue.bind_wake(WakeHandle::from_callback(move || {
                sender
                    .send(())
                    .expect("the fixture retains its wake receiver");
            }));
        });
        assert!(wakes.try_recv().is_ok());
        assert_eq!(comparisons(&queue), ["racing"]);
    }
}

#[test]
fn dropped_command_futures_still_publish_and_wake() {
    let queue = PendingMainWindowCommandQueue::default();
    let notifications = Arc::new(AtomicUsize::new(0));
    let observed = notifications.clone();
    queue.bind_wake(WakeHandle::from_callback(move || {
        observed.fetch_add(1, Ordering::Relaxed);
    }));
    let mut run = Run::new();
    run.push_segment(Segment::new("Test"));
    let sink = MainWindowCommandSink::new(
        Timer::new(run).unwrap().into_shared(),
        queue.clone(),
        MainWindowCommandBlocker::default(),
    );

    drop(sink.switch_to_next_comparison());
    assert_eq!(notifications.load(Ordering::Relaxed), 1);
    assert!(matches!(
        queue.drain().collect::<Vec<_>>().as_slice(),
        [PendingMainWindowCommand::NextComparison]
    ));
}
