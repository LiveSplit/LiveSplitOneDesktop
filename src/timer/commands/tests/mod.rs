//! Timer command admission, queue and reset-completion tests.

mod queue;
mod reset;

use crate::timer::commands::*;
use livesplit_core::{Run, Segment, TimerPhase};

#[test]
fn switching_timing_method_invalidates_only_an_active_attempt_decision() {
    let mut run = Run::new();
    run.push_segment(Segment::new("fixture.finish"));
    let timer = Timer::new(run).unwrap().into_shared();
    let sink = MainWindowCommandSink::new(
        timer.clone(),
        Default::default(),
        Default::default(),
        |_, _| {},
    );
    let mut live = timer.write().unwrap();
    let idle = sink.attempt_revision(&live);
    live.toggle_timing_method();
    assert_eq!(idle, sink.attempt_revision(&live));

    live.start().unwrap();
    let running = sink.attempt_revision(&live);
    live.toggle_timing_method();
    assert_ne!(running, sink.attempt_revision(&live));
}

#[test]
fn opening_a_run_draft_and_starting_an_attempt_are_mutually_exclusive() {
    use std::{sync::Barrier, thread};

    let mut run = Run::new();
    run.push_segment(Segment::new("Test"));
    let timer = Timer::new(run).unwrap().into_shared();
    let sink = MainWindowCommandSink::new(
        timer.clone(),
        Default::default(),
        Default::default(),
        |_, _| {},
    );
    // Release both callers together. Keep the draft (if acquired) alive
    // until the start has finished, just as the window owns it in the app.
    let barrier = Barrier::new(2);
    let draft = thread::scope(|scope| {
        scope.spawn(|| {
            barrier.wait();
            drop(sink.split_or_start());
        });
        barrier.wait();
        sink.begin_splits_edit()
    });
    let started = timer.read().unwrap().current_phase() == TimerPhase::Running;
    assert_ne!(draft.is_some(), started);
    drop(draft);
    assert!(!sink.editing_splits());
}

#[test]
fn a_candidate_stays_blocked_when_the_editor_closes() {
    let mut run = Run::new();
    run.push_segment(Segment::new("Test"));
    let timer = Timer::new(run).unwrap().into_shared();
    let dialogs = MainWindowCommandBlocker::default();

    let sink = MainWindowCommandSink::new(
        timer.clone(),
        PendingMainWindowCommandQueue::default(),
        dialogs.clone(),
        |_, _| {},
    );

    let (candidate, activation) = sink.deferred();
    dialogs.set_blocked(true);
    dialogs.set_blocked(false);
    drop(candidate.start());

    assert_eq!(
        timer.read().unwrap().current_phase(),
        TimerPhase::NotRunning
    );

    activation.set_blocked(false);
    dialogs.set_blocked(true);
    drop(candidate.start());

    assert_eq!(
        timer.read().unwrap().current_phase(),
        TimerPhase::NotRunning
    );

    dialogs.set_blocked(false);
    drop(candidate.start());
    assert_eq!(timer.read().unwrap().current_phase(), TimerPhase::Running);
}
