//! Windowless delivery and consent regressions. Actual core payloads stay on
//! an idle executor. Only local signaling futures run in the worker tests.

use crate::{
    integrations::the_run::{
        TheRunIntegration,
        delivery::{self, Kind, Queue},
    },
    storage::config::{Config, the_run::TheRunSettings},
    timer::commands::{
        MainWindowCommandBlocker, MainWindowCommandSink, PendingMainWindowCommandQueue,
    },
};
use livesplit_core::{
    Run, Segment, TimeSpan, Timer, TimerPhase,
    event::{CommandSink, Event},
};
use livesplit_gui::BackgroundExecutor;
use std::{future::Future, time::Duration};
use tokio::{
    runtime::Builder,
    sync::{mpsc, oneshot},
    time,
};

#[track_caller]
fn timer() -> Timer {
    let mut run = Run::new();
    run.set_game_name("Game");
    run.set_category_name("Category");
    run.push_segment(Segment::new("First"));
    run.push_segment(Segment::new("Last"));
    Timer::new(run).unwrap()
}

fn settings(live_tracking: bool, stats_uploading: bool) -> TheRunSettings {
    TheRunSettings {
        upload_key: "00000000-0000-0000-0000-000000000000".into(),
        live_tracking,
        stats_uploading,
    }
}

#[track_caller]
fn take_requests(integration: &TheRunIntegration) -> Vec<Kind> {
    integration
        .0
        .lock()
        .unwrap()
        .as_ref()
        .unwrap()
        .queue
        .drain_pending_kinds()
}

#[test]
fn commands_notify_even_when_their_futures_are_dropped_and_failures_do_not() {
    let timer = timer().into_shared();
    let blocker = MainWindowCommandBlocker::default();

    let integration = TheRunIntegration::default();
    let observer = integration.clone();
    let sink = MainWindowCommandSink::new(
        timer.clone(),
        PendingMainWindowCommandQueue::default(),
        blocker.clone(),
        move |event, timer| observer.handle_event(event, timer),
    );

    let (executor, _idle) = BackgroundExecutor::idle_for_tests().unwrap();
    let integration = &integration;
    integration.configure(settings(true, false), &executor);
    blocker.set_blocked(true);
    drop(sink.start());
    assert!(take_requests(integration).is_empty());
    blocker.set_blocked(false);
    drop(sink.start());
    assert_eq!(take_requests(integration), [Kind::Live]);
    drop(sink.start()); // Already running: no event and no duplicate upload.
    drop(sink.initialize_game_time());
    drop(sink.set_game_time(TimeSpan::from_seconds(1.0)));
    assert!(take_requests(integration).is_empty());
    drop(sink.pause());
    assert_eq!(take_requests(integration), [Kind::Live]);
    drop(sink.resume());
    assert_eq!(take_requests(integration), [Kind::Live]);
    drop(sink.split());
    assert_eq!(take_requests(integration), [Kind::Live]);
    drop(sink.undo_split());
    assert_eq!(take_requests(integration), [Kind::Live]);
    drop(sink.skip_split());
    assert_eq!(take_requests(integration), [Kind::Live]);
    drop(sink.split());
    assert_eq!(take_requests(integration), [Kind::Live]);

    assert_eq!(timer.read().unwrap().current_phase(), TimerPhase::Ended);
    drop(sink.split());
    assert!(take_requests(integration).is_empty());
}

#[test]
fn stats_only_uploads_finished_attempts_and_resets() {
    let integration = TheRunIntegration::default();
    let (executor, _idle) = BackgroundExecutor::idle_for_tests().unwrap();
    integration.configure(settings(false, true), &executor);
    let mut timer = timer();
    let start = timer.start().unwrap();
    integration.handle_event(start, &timer);
    let split = timer.split().unwrap();
    integration.handle_event(split, &timer);
    assert!(take_requests(&integration).is_empty());
    let event = timer.split().unwrap();
    assert_eq!(event, Event::Finished);
    integration.handle_event(event, &timer);
    assert_eq!(take_requests(&integration), [Kind::Stats]);
    let event = timer.reset(true).unwrap();
    integration.handle_event(event, &timer);
    assert_eq!(take_requests(&integration), [Kind::Stats]);
    assert_eq!(timer.run().attempt_history().len(), 1);
}

#[test]
fn incomplete_runs_and_invalid_keys_never_produce_requests() {
    let integration = TheRunIntegration::default();
    let (executor, _idle) = BackgroundExecutor::idle_for_tests().unwrap();
    let mut invalid = settings(true, true);
    invalid.upload_key.clear();
    integration.configure(invalid, &executor);
    assert!(integration.0.lock().unwrap().is_none());

    integration.configure(settings(true, true), &executor);
    let mut run = Run::new();
    run.push_segment(Segment::new("Unnamed game/category"));
    let mut timer = Timer::new(run).unwrap();
    integration.handle_event(timer.start().unwrap(), &timer);
    integration.handle_event(timer.split().unwrap(), &timer);
    assert!(take_requests(&integration).is_empty());
}

// No HTTP future enters the driven runtime. Test payloads report their
// own progress, so cancellation and delivery ordering need no sleeps.
#[track_caller]
fn run_deliveries<F: Future<Output = ()>>(test: impl FnOnce(BackgroundExecutor) -> F) {
    let runtime = Builder::new_current_thread().enable_time().build().unwrap();
    let executor = BackgroundExecutor::for_test_runtime(runtime.handle());
    runtime.block_on(async {
        time::timeout(Duration::from_secs(10), test(executor))
            .await
            .expect("delivery worker made no progress")
    });
}

#[track_caller]
fn enqueue(queue: &mut Queue, kind: Kind, request: impl Future<Output = ()> + Send + 'static) {
    match kind {
        Kind::Live => queue.live(request),
        Kind::Stats => queue.stats(|| Some(request)),
    }
}

#[track_caller]
fn record(
    queue: &mut Queue,
    recorder: &mpsc::UnboundedSender<(Kind, usize)>,
    kind: Kind,
    value: usize,
) {
    let recorder = recorder.clone();
    enqueue(queue, kind, async move {
        recorder
            .send((kind, value))
            .expect("test retains the delivery recorder");
    });
}

#[test]
fn stalled_delivery_keeps_the_latest_live_state_and_preserves_accepted_stats_in_order() {
    run_deliveries(|executor| async move {
        let mut queue = Queue::new(&executor);
        let (started, running) = oneshot::channel();
        let (release, wait) = oneshot::channel();
        queue.live(async move {
            started.send(()).unwrap();
            wait.await.unwrap();
        });
        running.await.unwrap();

        let (recorder, mut received) = mpsc::unbounded_channel();
        let limit = delivery::MAX_PENDING_STATS;
        for index in 0..limit {
            // Multiple full snapshots arrive between each accepted file.
            for live in 0..64 {
                record(&mut queue, &recorder, Kind::Live, live);
            }
            record(&mut queue, &recorder, Kind::Stats, index);
        }
        queue.stats(|| -> Option<std::future::Ready<()>> {
            panic!("a full queue must decline the upload before serializing a splits file")
        });
        assert!(received.try_recv().is_err());
        release.send(()).unwrap();

        // The retained live snapshot belongs to the last event, after the
        // preceding files and before that event's own statistics.
        for index in 0..limit - 1 {
            assert_eq!(received.recv().await, Some((Kind::Stats, index)));
        }
        assert_eq!(received.recv().await, Some((Kind::Live, 63)));
        assert_eq!(received.recv().await, Some((Kind::Stats, limit - 1)));
        record(&mut queue, &recorder, Kind::Stats, limit);
        assert_eq!(received.recv().await, Some((Kind::Stats, limit)));
    });
}

#[derive(Clone, Copy)]
enum Change {
    DisableLive,
    DisableStats,
    DisableBoth,
    ReplaceKey,
    ClearKey,
}

#[test]
fn opting_out_cancels_in_flight_and_pending_work_without_reviving_it_on_opt_in() {
    run_deliveries(|executor| async move {
        for (change, stalled) in [
            (Change::DisableLive, Kind::Live),
            (Change::DisableStats, Kind::Stats),
            (Change::DisableBoth, Kind::Live),
            (Change::ReplaceKey, Kind::Stats),
            (Change::ClearKey, Kind::Live),
        ] {
            let integration = TheRunIntegration::default();
            let original = settings(true, true);
            integration.configure(original.clone(), &executor);
            let (started, running) = oneshot::channel();
            let (mut until_cancelled, wait) = oneshot::channel::<()>();
            {
                let mut active = integration.0.lock().unwrap();
                enqueue(&mut active.as_mut().unwrap().queue, stalled, async move {
                    started.send(()).unwrap();
                    wait.await.unwrap();
                });
            }
            running.await.unwrap();

            let (recorder, mut received) = mpsc::unbounded_channel();
            {
                let mut active = integration.0.lock().unwrap();
                let queue = &mut active.as_mut().unwrap().queue;
                record(queue, &recorder, Kind::Live, 1);
                record(queue, &recorder, Kind::Stats, 2);
            }
            let mut changed = original.clone();
            match change {
                Change::DisableLive => changed.live_tracking = false,
                Change::DisableStats => changed.stats_uploading = false,
                Change::DisableBoth => {
                    changed.live_tracking = false;
                    changed.stats_uploading = false;
                }
                Change::ReplaceKey => changed.upload_key.replace_range(..1, "1"),
                Change::ClearKey => changed.upload_key.clear(),
            }
            integration.configure(changed, &executor);
            // Do both configuration changes before yielding to the worker.
            // A mere check of the latest booleans would admit old payloads.
            integration.configure(original, &executor);
            {
                let mut active = integration.0.lock().unwrap();
                record(
                    &mut active.as_mut().unwrap().queue,
                    &recorder,
                    Kind::Stats,
                    3,
                );
            }

            until_cancelled.closed().await;
            match change {
                Change::DisableLive => {
                    assert_eq!(received.recv().await, Some((Kind::Stats, 2)))
                }
                Change::DisableStats => {
                    assert_eq!(received.recv().await, Some((Kind::Live, 1)))
                }
                Change::DisableBoth | Change::ReplaceKey | Change::ClearKey => {}
            }
            assert_eq!(received.recv().await, Some((Kind::Stats, 3)));
            assert!(received.try_recv().is_err());
        }
    });
}

#[test]
fn a_same_key_partial_opt_out_preserves_the_other_in_flight_transfer() {
    run_deliveries(|executor| async move {
        let integration = TheRunIntegration::default();
        integration.configure(settings(true, true), &executor);
        let (started, running) = oneshot::channel();
        let (finish, wait) = oneshot::channel();
        let (done, completed) = oneshot::channel();
        integration
            .0
            .lock()
            .unwrap()
            .as_mut()
            .unwrap()
            .queue
            .stats(|| {
                Some(async move {
                    started.send(()).unwrap();
                    wait.await.unwrap();
                    done.send(()).unwrap();
                })
            });
        running.await.unwrap();
        integration.configure(settings(false, true), &executor);
        finish.send(()).unwrap();
        completed.await.unwrap();
    });
}

#[test]
fn finish_and_reset_capture_separate_live_and_stats_requests() {
    let integration = TheRunIntegration::default();
    let (executor, _idle) = BackgroundExecutor::idle_for_tests().unwrap();
    integration.configure(settings(true, true), &executor);
    let mut timer = timer();
    let start = timer.start().unwrap();
    integration.handle_event(start, &timer);
    let split = timer.split().unwrap();
    integration.handle_event(split, &timer);
    assert_eq!(take_requests(&integration), [Kind::Live]);
    let finish = timer.split().unwrap();
    integration.handle_event(finish, &timer);
    assert_eq!(take_requests(&integration), [Kind::Live, Kind::Stats]);
    let reset = timer.reset(true).unwrap();
    integration.handle_event(reset, &timer);
    assert_eq!(take_requests(&integration), [Kind::Live, Kind::Stats]);
}

#[test]
fn disabling_live_before_the_worker_runs_keeps_only_the_captured_files() {
    let integration = TheRunIntegration::default();
    let (executor, _idle) = BackgroundExecutor::idle_for_tests().unwrap();
    integration.configure(settings(true, true), &executor);
    let mut timer = timer();
    integration.handle_event(timer.start().unwrap(), &timer);
    for _ in 0..32 {
        integration.handle_event(timer.pause().unwrap(), &timer);
        integration.handle_event(timer.resume().unwrap(), &timer);
    }
    integration.handle_event(timer.split().unwrap(), &timer);
    integration.handle_event(timer.split().unwrap(), &timer);
    integration.handle_event(timer.reset(true).unwrap(), &timer);

    integration.configure(settings(false, true), &executor);
    integration.configure(settings(true, true), &executor);
    assert_eq!(take_requests(&integration), [Kind::Stats, Kind::Stats]);
}

#[test]
fn defaults_disable_uploads_and_saved_preferences_round_trip() {
    let mut config = Config::default();
    let defaults = config.the_run_settings();
    assert!(defaults.upload_key.is_empty());
    assert!(defaults.live_tracking && defaults.stats_uploading);
    config.set_the_run_settings(settings(false, true));
    let json = serde_json::to_string(&config).unwrap();
    let reloaded: Config = serde_json::from_str(&json).unwrap();
    let saved = reloaded.the_run_settings();
    assert_eq!(saved.upload_key, settings(false, true).upload_key);
    assert!(!saved.live_tracking);
    assert!(saved.stats_uploading);
}
