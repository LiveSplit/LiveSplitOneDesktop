//! Exercises task delivery, cancellation and shutdown with a real worker owner.

use crate::{BackgroundExecutor, WakeHandle, runtime::background::BackgroundRuntime};
use std::{future, sync::mpsc, time::Duration};
use tokio::sync::oneshot;

#[test]
fn completion_is_published_before_the_ui_wakes() {
    let runtime = BackgroundRuntime::new().unwrap();
    let (wake, wakes) = mpsc::channel();
    let executor = runtime.executor(WakeHandle::from_callback(move || {
        let _ = wake.send(());
    }));
    let (finish, finished) = oneshot::channel();
    let mut task = executor.spawn(async move {
        finished.await.unwrap();
        42
    });
    assert!(task.take_result().is_none());
    finish.send(()).unwrap();
    wakes.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(task.take_result().unwrap().unwrap(), 42);
    assert!(task.take_result().is_none());
}

#[test]
fn dropping_a_task_cancels_its_future_without_delivery() {
    struct SignalDrop(mpsc::Sender<()>);
    impl Drop for SignalDrop {
        fn drop(&mut self) {
            let _ = self.0.send(());
        }
    }

    let runtime = BackgroundRuntime::new().unwrap();
    let (wake, wakes) = mpsc::channel();
    let executor = runtime.executor(WakeHandle::from_callback(move || {
        let _ = wake.send(());
    }));
    let (dropped, drops) = mpsc::channel();
    let (started, starts) = mpsc::channel();
    let task = executor.spawn(async move {
        let _guard = SignalDrop(dropped);
        started.send(()).unwrap();
        future::pending::<()>().await;
    });
    starts.recv_timeout(Duration::from_secs(5)).unwrap();
    drop(task);
    drops.recv_timeout(Duration::from_secs(5)).unwrap();
    // A fresh job proves the executor still processes completions after
    // cancellation. Only this job should cause a UI wake.
    let mut next = executor.spawn(async { 7 });
    wakes.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(next.take_result().unwrap().unwrap(), 7);
    assert!(wakes.try_recv().is_err());
}

#[test]
fn idle_executors_accept_work_without_running_it() {
    let (executor, runtime) = BackgroundExecutor::idle_for_tests().unwrap();
    let (ran, runs) = mpsc::channel();
    let mut task = executor.spawn(async move {
        let _ = ran.send(());
    });

    assert!(task.take_result().is_none());
    assert!(runs.recv_timeout(Duration::from_millis(50)).is_err());
    drop(runtime);
    assert!(runs.try_recv().is_err());
}

#[test]
fn a_panicking_job_reports_failure_instead_of_leaving_loading_stuck() {
    let runtime = BackgroundRuntime::new().unwrap();
    let (wake, wakes) = mpsc::channel();
    let executor = runtime.executor(WakeHandle::from_callback(move || {
        let _ = wake.send(());
    }));
    let mut task = executor.spawn(async { panic!("test worker panic") });
    wakes.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(task.take_result().unwrap().unwrap_err().is_panic());
}
