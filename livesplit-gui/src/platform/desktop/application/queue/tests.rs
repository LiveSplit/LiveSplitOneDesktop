//! Windowless coverage of request ownership, termination replies and teardown.

use crate::{
    WakeHandle,
    host::menu as menu_bar,
    input::Navigation,
    platform::desktop::application::{
        Request,
        editing::{Publication, State},
        queue::Queue,
        window_target,
    },
    text::editor::editing::{Action, Availability, Context, Focus},
};
use std::{
    path::PathBuf,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

fn queue() -> (Rc<Queue>, Arc<AtomicUsize>) {
    let wakes = Arc::new(AtomicUsize::new(0));
    let count = wakes.clone();
    let queue = Queue::new(WakeHandle::from_callback(move || {
        count.fetch_add(1, Ordering::Relaxed);
    }));
    (queue, wakes)
}

#[test]
fn activation_is_ordered_with_menu_actions_and_ignored_after_shutdown() {
    let (queue, wakes) = queue();
    let producer = Queue::producer(&queue);
    producer.activation_changed(true);
    producer.reopen();
    producer.activation_changed(false);
    let requests = queue.take_requests();
    assert_eq!(
        requests
            .iter()
            .map(Request::needs_committed_text)
            .collect::<Vec<_>>(),
        [false, true, false],
    );
    assert_eq!(
        requests,
        [
            Request::Activation(true),
            Request::Reopen,
            Request::Activation(false)
        ]
    );
    queue.close();
    producer.activation_changed(true);
    assert!(queue.take_requests().is_empty());
    assert_eq!(wakes.load(Ordering::Relaxed), 3);
}

#[test]
fn close_requests_keep_arrival_order_and_cannot_wake_a_closed_session() {
    let (queue, wakes) = queue();
    let producer = Queue::producer(&queue);
    let source = window_target::Source::new(crate::WindowId::from_raw(1));
    let request = source.request();
    producer.close_window(request.clone());
    producer.navigate(request.clone(), Navigation::Back);
    producer.reopen();

    assert_eq!(
        queue.take_requests(),
        [
            Request::Close(request.clone()),
            Request::Navigate(request.clone(), Navigation::Back),
            Request::Reopen
        ],
    );

    assert_eq!(wakes.load(Ordering::Relaxed), 3);

    queue.close();
    producer.close_window(request);
    assert!(queue.take_requests().is_empty());
    assert_eq!(wakes.load(Ordering::Relaxed), 3);
}

#[test]
fn edit_delivery_retains_weak_identity_and_does_not_revive_a_closed_queue() {
    let (queue, wakes) = queue();
    let producer = Queue::producer(&queue);
    let focus = Focus::default();
    let source = crate::WindowId::from_raw(1);
    let mut state = State::default();
    state.publish(Some(Publication {
        source,
        target: source,
        editor: Context::new(
            focus.token(),
            Availability {
                can_undo: true,
                ..Availability::default()
            },
        ),
    }));
    let request = state.request(source, Action::Undo).unwrap();
    producer.edit(request.clone());
    producer.menu_command(menu_bar::Command {
        generation: 1,
        index: 0,
    });

    assert_eq!(
        queue.take_requests(),
        [
            Request::Edit(request.clone()),
            Request::Menu(menu_bar::Command {
                generation: 1,
                index: 0
            })
        ]
    );

    assert_eq!(wakes.load(Ordering::Relaxed), 2);
    queue.close();
    producer.edit(request);
    assert!(queue.take_requests().is_empty());
    assert_eq!(wakes.load(Ordering::Relaxed), 2);
}

#[test]
fn requests_retain_owned_paths_and_arrival_order_without_idle_wakes() {
    let (queue, wakes) = queue();
    let producer = Queue::producer(&queue);
    producer.open_files(Vec::new());
    assert!(queue.take_requests().is_empty());
    assert_eq!(wakes.load(Ordering::Relaxed), 0);

    let paths = vec![PathBuf::from("run.lss"), PathBuf::from("layout.ls1l")];
    producer.open_files(paths.clone());
    producer.reopen();
    assert!(producer.request_quit());

    assert_eq!(
        queue.take_requests(),
        [Request::OpenFiles(paths), Request::Reopen, Request::Quit]
    );

    assert_eq!(wakes.load(Ordering::Relaxed), 3);

    assert!(queue.take_requests().is_empty());
    assert!(queue.take_requests().is_empty());
    assert_eq!(wakes.load(Ordering::Relaxed), 3);
}

#[test]
fn termination_coalesces_until_the_native_reply_and_cancel_allows_retry() {
    let (queue, wakes) = queue();
    let producer = Queue::producer(&queue);
    assert!(!queue.queue_reply(false));
    assert!(!queue.finish_reply(false));
    assert!(!queue.termination_pending());

    assert!(producer.request_quit());
    assert!(producer.request_quit());
    assert_eq!(queue.take_requests(), [Request::Quit]);
    assert!(queue.termination_pending());
    assert_eq!(wakes.load(Ordering::Relaxed), 1);

    assert!(queue.queue_reply(false));
    assert!(!queue.queue_reply(true));
    assert!(!queue.finish_reply(true));
    assert!(producer.request_quit());
    assert!(queue.take_requests().is_empty());
    assert!(queue.termination_pending());
    assert!(queue.finish_reply(false));
    assert!(!queue.finish_reply(false));
    assert!(!queue.termination_pending());

    assert!(producer.request_quit());
    assert_eq!(queue.take_requests(), [Request::Quit]);
    assert!(queue.queue_reply(true));
    assert!(queue.finish_reply(true));
    assert!(!queue.termination_pending());
    assert_eq!(wakes.load(Ordering::Relaxed), 2);
}

#[test]
fn shutdown_discards_work_and_invalidates_scheduled_replies() {
    for reply in [None, Some(false), Some(true)] {
        let (queue, wakes) = queue();
        let producer = Queue::producer(&queue);
        producer.reopen();
        assert!(producer.request_quit());

        if let Some(allowed) = reply {
            assert!(queue.queue_reply(allowed));
        }

        assert!(queue.close());
        assert!(!queue.close());
        assert!(!queue.termination_pending());
        assert!(queue.take_requests().is_empty());
        assert!(!queue.finish_reply(false));
        assert!(!queue.finish_reply(true));
        assert!(!producer.request_quit());
        producer.reopen();
        producer.open_files(vec![PathBuf::from("late.lss")]);
        assert!(queue.take_requests().is_empty());
        assert_eq!(wakes.load(Ordering::Relaxed), 2);
    }
}

#[test]
fn producers_do_not_keep_the_session_alive_or_wake_a_later_session() {
    let (queue, wakes) = queue();
    let weak = Rc::downgrade(&queue);
    let producer = Queue::producer(&queue);
    assert!(!queue.close());
    drop(queue);
    assert!(weak.upgrade().is_none());

    assert!(!producer.request_quit());
    producer.reopen();
    producer.open_files(vec![PathBuf::from("late.lss")]);
    assert_eq!(wakes.load(Ordering::Relaxed), 0);
}

#[test]
fn menu_callbacks_preserve_item_identity_and_late_notifications_are_inert() {
    let (queue, wakes) = queue();
    let producer = Queue::producer(&queue);

    let command = menu_bar::Command {
        generation: 9,
        index: 3,
    };

    producer.menu_command(command);
    producer.wake();
    assert_eq!(queue.take_requests(), [Request::Menu(command)]);
    assert_eq!(wakes.load(Ordering::Relaxed), 2);
    assert!(!queue.close());
    producer.menu_command(command);
    producer.wake();
    assert!(queue.take_requests().is_empty());
    assert_eq!(wakes.load(Ordering::Relaxed), 2);
}
