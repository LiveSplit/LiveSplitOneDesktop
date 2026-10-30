//! Admission and cancellation tests using real blocking preparation jobs.
//!
//! Test-owned gates and channel handshakes need no filesystem, network or GUI.
//! Manual polls register waiting operations deterministically; bounded fixture
//! workers fail on a broken release protocol instead of hanging the test process.

use crate::auto_splitter_catalog::preparation::*;
use std::{
    future::Future,
    pin::pin,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    task::{Context, Poll, Waker},
    time::Duration,
};
use tokio::{
    runtime::{Builder, Runtime},
    sync::{TryAcquireError, oneshot},
    task::{JoinError, JoinHandle},
    time,
};

// Ten seconds bounds deadlock failures while allowing a busy test machine to
// schedule fixture workers. Ordering assertions use handshakes, never this delay.
const FIXTURE_TIMEOUT: Duration = Duration::from_secs(10);

fn runtime() -> Runtime {
    Builder::new_current_thread().enable_all().build().unwrap()
}

async fn blocked_job(gate: PreparationGate) -> (JoinHandle<Result<(), Error>>, mpsc::Sender<()>) {
    let (entered, started) = oneshot::channel();
    let (release, released) = mpsc::channel();
    let task = tokio::spawn(async move {
        gate.run(move || {
            entered
                .send(())
                .expect("the fixture retains its start receiver");
            released
                .recv_timeout(FIXTURE_TIMEOUT)
                .expect("the fixture releases its blocking job before timeout");
        })
        .await
    });
    time::timeout(FIXTURE_TIMEOUT, started)
        .await
        .unwrap()
        .unwrap();
    (task, release)
}

#[test]
fn cloned_gates_serialize_running_preparations() {
    runtime().block_on(async {
        let gate = PreparationGate::new();
        let clone = gate.clone();
        let (first, release) = blocked_job(gate).await;
        assert!(matches!(
            clone.0.try_acquire(),
            Err(TryAcquireError::NoPermits)
        ));
        let mut next = pin!(clone.run(|| "second"));
        assert!(matches!(
            next.as_mut().poll(&mut Context::from_waker(Waker::noop())),
            Poll::Pending
        ));

        release.send(()).unwrap();
        first.await.unwrap().unwrap();
        assert_eq!(next.await.unwrap(), "second");
    });
}

#[test]
fn cancelling_a_receiver_keeps_running_work_admitted_until_return() {
    runtime().block_on(async {
        let gate = PreparationGate::new();
        let (first, release) = blocked_job(gate.clone()).await;
        first.abort();
        assert!(first.await.unwrap_err().is_cancelled());
        // The async owner is gone; the blocking closure must still own admission.
        assert!(matches!(
            gate.0.try_acquire(),
            Err(TryAcquireError::NoPermits)
        ));
        let mut next = pin!(gate.run(|| "after cancelled receiver"));
        assert!(matches!(
            next.as_mut().poll(&mut Context::from_waker(Waker::noop())),
            Poll::Pending
        ));

        release.send(()).unwrap();
        assert_eq!(next.await.unwrap(), "after cancelled receiver");
    });
}

#[test]
fn cancelling_a_waiter_does_not_run_its_work_or_block_later_jobs() {
    runtime().block_on(async {
        let gate = PreparationGate::new();
        let (first, release) = blocked_job(gate.clone()).await;
        let ran = Arc::new(AtomicBool::new(false));
        let observed = ran.clone();
        {
            let mut waiting = pin!(gate.run(move || observed.store(true, Ordering::Relaxed)));
            assert!(matches!(
                waiting
                    .as_mut()
                    .poll(&mut Context::from_waker(Waker::noop())),
                Poll::Pending
            ));
        }

        assert!(!ran.load(Ordering::Relaxed));
        release.send(()).unwrap();
        first.await.unwrap().unwrap();
        assert_eq!(gate.run(|| "next").await.unwrap(), "next");
        assert!(!ran.load(Ordering::Relaxed));
    });
}

#[test]
fn independent_gates_do_not_share_a_process_global_limit() {
    runtime().block_on(async {
        let first_gate = PreparationGate::new();
        let (first, release) = blocked_job(first_gate.clone()).await;
        let independent = PreparationGate::new();

        assert_eq!(
            time::timeout(FIXTURE_TIMEOUT, independent.run(|| "independent"))
                .await
                .unwrap()
                .unwrap(),
            "independent"
        );

        assert!(matches!(
            first_gate.0.try_acquire(),
            Err(TryAcquireError::NoPermits)
        ));
        release.send(()).unwrap();
        first.await.unwrap().unwrap();
    });
}

#[test]
fn work_errors_and_panics_release_admission() {
    runtime().block_on(async {
        let gate = PreparationGate::new();
        let result = gate.run(|| Err::<(), _>("work error")).await.unwrap();
        assert_eq!(result, Err("work error"));
        let error = gate
            .run::<()>(|| panic!("fixture work panics"))
            .await
            .unwrap_err();

        assert!(
            error
                .downcast_ref::<JoinError>()
                .is_some_and(JoinError::is_panic)
        );

        assert_eq!(gate.run(|| "recovered").await.unwrap(), "recovered");
    });
}
