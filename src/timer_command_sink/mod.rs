//! Timer command adapters, deferred main-window commands and reset completion.
//!
//! Immediate timer mutations retain their command-sink semantics; application
//! workflows drain queued commands on the UI thread. Queue clones share one
//! originating wake target, bound once after runtime startup. Publish commands
//! and release the queue lock before notifying; workers never access UI state.
//! Each producer carries its own admission gate. Suspending hotkeys must not gate
//! auto splitters or menu controls. Candidate activation has an independent gate.

use livesplit_core::{
    Run, SharedTimer, StoredAutoSplitterSettings, TimeSpan, Timer, TimerPhase, TimingMethod,
    event::{self, CommandSink, TimerQuery},
};
use livesplit_gui::{WakeHandle, diagnostics};
use std::{
    borrow::Cow,
    future::{Ready, ready},
    mem,
    pin::Pin,
    sync::{
        Arc, Mutex, OnceLock, RwLockReadGuard,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    task::{self, Context, Poll},
};
use tokio::sync::oneshot;

/// Alternative dialog responses share the authority to answer one request.
/// Only the queue and workflow own this handle. When the last one disappears,
/// the waiting caller observes cancellation even if it still owns its future.
#[derive(Clone)]
pub struct ResetRequestCompletion(Arc<Mutex<Option<oneshot::Sender<event::Result>>>>);

enum ResetResult {
    Waiting(oneshot::Receiver<event::Result>),
    Completed(event::Result),
}

#[derive(Clone, Default)]
pub struct MainWindowCommandBlocker(Arc<AtomicBool>);

/// A full-run draft owns start admission until its final apply or discard.
pub struct SplitsEditSession {
    pub run: Run,
    pub guard: AttemptStartGuard,
}

/// Only the owning draft releases this gate. All timer producers share it.
pub struct AttemptStartGuard(MainWindowCommandBlocker);

impl Drop for AttemptStartGuard {
    fn drop(&mut self) {
        self.0.set_blocked(false);
    }
}

#[cfg(test)]
impl From<Run> for SplitsEditSession {
    fn from(run: Run) -> Self {
        Self {
            run,
            guard: AttemptStartGuard(MainWindowCommandBlocker::default()),
        }
    }
}

impl MainWindowCommandBlocker {
    pub fn set_blocked(&self, blocked: bool) {
        self.0.store(blocked, Ordering::Relaxed);
    }

    pub fn is_blocked(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

impl ResetRequestCompletion {
    /// The caller can discard the returned future (as hotkeys do) without
    /// cancelling the queued command. Only abandoning the response side can
    /// cancel a reset before the timer answers it.
    pub fn pair() -> (Self, impl Future<Output = event::Result> + Unpin) {
        let (sender, receiver) = oneshot::channel();
        (
            Self(Arc::new(Mutex::new(Some(sender)))),
            ResetResult::Waiting(receiver),
        )
    }

    /// Publish only the first outcome. Release the mutex before sending, since
    /// waking the executor can synchronously reenter the command machinery.
    pub fn complete(&self, result: event::Result) {
        let sender = self
            .0
            .lock()
            .expect("reset completion lock should not be poisoned")
            .take();
        if let Some(sender) = sender {
            // A fire-and-forget caller needs the reset effect but no reply.
            let _ = sender.send(result);
        }
    }
}

impl Future for ResetResult {
    type Output = event::Result;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        match &mut *self {
            Self::Waiting(receiver) => {
                // Closing the question drops its buttons without invoking one.
                // Treat that as Cancel while leaving the live attempt alone.
                let result = task::ready!(Pin::new(receiver).poll(cx))
                    .unwrap_or(Err(event::Error::RunnerDecidedAgainstReset));
                *self = Self::Completed(result);
                Poll::Ready(result)
            }
            Self::Completed(result) => Poll::Ready(*result),
        }
    }
}

pub enum PendingMainWindowCommand {
    Reset {
        save_attempt: Option<bool>,
        completion: ResetRequestCompletion,
    },
    PreviousComparison,
    NextComparison,
    SetComparison {
        name: String,
        completion: oneshot::Sender<event::Result>,
    },
    ToggleTimingMethod,
    SetTimingMethod(TimingMethod),
}

#[derive(Clone, Default)]
pub struct PendingMainWindowCommandQueue(Arc<PendingMainWindowCommands>);

#[derive(Default)]
struct PendingMainWindowCommands {
    commands: Mutex<PendingState>,
    // The queue exists before the event loop. Bind its target once rather than
    // redirecting late producers when another application starts. This cell is
    // instance-owned and never stores widget state or a background executor.
    wake: OnceLock<WakeHandle>,
}

#[derive(Default)]
struct PendingState {
    entries: Vec<QueuedCommand>,
    // Immediate commands mutate the timer on their producer's thread. Retain a
    // coalesced invalidation separately from deferred workflow commands so the
    // stopped UI can sleep without losing starts, metadata or game-time changes.
    // Sharing the queue lock also synchronizes a change racing initial wake
    // binding. An independent atomic plus an unbound wake could both be missed
    // by the other thread, leaving a stopped timer asleep indefinitely.
    timer_changed: bool,
}

struct QueuedCommand {
    command: PendingMainWindowCommand,
    blocker: Option<MainWindowCommandBlocker>,
}

impl QueuedCommand {
    fn into_ready(self) -> Option<PendingMainWindowCommand> {
        if self.blocker.is_some_and(|blocker| blocker.is_blocked()) {
            match self.command {
                PendingMainWindowCommand::Reset { completion, .. } => {
                    completion.complete(Err(event::Error::Busy));
                }
                PendingMainWindowCommand::SetComparison { completion, .. } => {
                    // Menu callers can discard their reply before delivery.
                    let _ = completion.send(Err(event::Error::Busy));
                }
                _ => {}
            }

            None
        } else {
            Some(self.command)
        }
    }
}

impl PendingMainWindowCommandQueue {
    /// Attach the originating runtime and notify any commands queued at startup.
    /// Rebinding is rejected so retained producers cannot target another loop.
    pub fn bind_wake(&self, wake: WakeHandle) {
        if self.0.wake.set(wake.clone()).is_err() {
            diagnostics::report(format_args!(
                "Main-window command queue already has a runtime wake target"
            ));
            return;
        }

        let needs_wake = match self.0.commands.lock() {
            Ok(commands) => commands.timer_changed || !commands.entries.is_empty(),
            Err(error) => {
                diagnostics::report(format_args!(
                    "Failed to inspect startup main-window commands: {error}"
                ));
                // Also notify the consumer on failure so it can report its own
                // failed drain rather than silently leaving the queue asleep.
                true
            }
        };

        // Publish the target before checking the queue: a racing push either
        // appears in this check or sees the installed handle itself. Both paths
        // release the command lock before invoking a possibly reentrant effect.
        if needs_wake {
            wake.wake();
        }
    }

    /// Publish an immediate timer change after releasing its write lock. Only
    /// the first unconsumed change wakes; all later changes share that redraw.
    fn notify_timer_changed(&self) {
        let notify = match self.0.commands.lock() {
            Ok(mut pending) => !mem::replace(&mut pending.timer_changed, true),
            Err(error) => {
                diagnostics::report(format_args!("Failed to publish a timer change: {error}"));
                true
            }
        };

        if notify && let Some(wake) = self.0.wake.get() {
            wake.wake();
        }
    }

    /// Consume immediate-command invalidation without allocating a command or
    /// timer snapshot. The timer's own lock synchronizes its published data.
    pub fn take_timer_changed(&self) -> bool {
        match self.0.commands.lock() {
            Ok(mut pending) => mem::take(&mut pending.timer_changed),
            Err(error) => {
                diagnostics::report(format_args!("Failed to inspect timer changes: {error}"));
                false
            }
        }
    }

    #[cfg(test)]
    pub fn push(&self, command: PendingMainWindowCommand) {
        self.push_from(command, None);
    }

    fn push_from(
        &self,
        command: PendingMainWindowCommand,
        blocker: Option<MainWindowCommandBlocker>,
    ) {
        match self.0.commands.lock() {
            Ok(mut commands) => commands.entries.push(QueuedCommand { command, blocker }),
            Err(error) => diagnostics::report(format_args!(
                "Failed to queue a main-window command: {error}"
            )),
        }

        if let Some(wake) = self.0.wake.get() {
            wake.wake();
        }
    }

    /// Release the queue lock before checking each producer's admission or
    /// completing a rejected request. Iteration stays lazy: an earlier command
    /// may open a dialog and suspend hotkeys before the next one is delivered.
    pub fn drain(&self) -> impl Iterator<Item = PendingMainWindowCommand> + use<> {
        let commands = match self.0.commands.lock() {
            Ok(mut commands) => mem::take(&mut commands.entries),
            Err(error) => {
                diagnostics::report(format_args!(
                    "Failed to drain main-window commands: {error}"
                ));
                Vec::new()
            }
        };

        commands.into_iter().filter_map(QueuedCommand::into_ready)
    }
}

#[cfg(test)]
mod queue_tests;
#[cfg(test)]
mod reset_tests;

/// Receives each successful timer event under the same timer lock as its
/// mutation. Observers may capture a snapshot but must never relock the timer.
type EventObserver = dyn Fn(event::Event, &Timer) + Send + Sync;

#[derive(Clone)]
pub struct MainWindowCommandSink {
    timer: SharedTimer,
    pending_commands: PendingMainWindowCommandQueue,
    command_blocker: MainWindowCommandBlocker,
    activation_blocker: Option<MainWindowCommandBlocker>,
    editing_splits: MainWindowCommandBlocker,
    attempt_changes: Arc<AtomicU64>,
    observe_event: Arc<EventObserver>,
}

/// Identifies the attempt progress a save or reset decision concerned. The
/// timing method affects which PB core would adopt during an attempt. Changing
/// it while idle is a display preference and leaves the splits file alone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AttemptRevision {
    changes: u64,
    timing_method: Option<TimingMethod>,
}

impl MainWindowCommandSink {
    pub fn new(
        timer: SharedTimer,
        pending_commands: PendingMainWindowCommandQueue,
        command_blocker: MainWindowCommandBlocker,
        observe_event: impl Fn(event::Event, &Timer) + Send + Sync + 'static,
    ) -> Self {
        Self {
            timer,
            pending_commands,
            command_blocker,
            activation_blocker: None,
            editing_splits: MainWindowCommandBlocker::default(),
            attempt_changes: Arc::default(),
            observe_event: Arc::new(observe_event),
        }
    }

    /// Sample while holding this sink's timer lock. Commands advance the
    /// counter under the same lock, so checking it and taking a save snapshot
    /// or applying a reset are one ordered operation.
    pub fn attempt_revision(&self, timer: &Timer) -> AttemptRevision {
        AttemptRevision {
            changes: self.attempt_changes.load(Ordering::Relaxed),
            timing_method: (timer.current_phase() != TimerPhase::NotRunning)
                .then(|| timer.current_timing_method()),
        }
    }

    /// Execute a UI-approved reset under the same lock as its final revision
    /// check. An explicit reset policy has no pending interactive decision.
    /// Only a reset that reached core can complete the caller's request. The
    /// predicate runs under the write lock and must use the supplied run view
    /// without reentering the timer.
    pub fn reset_if_current(
        &self,
        accepts: impl FnOnce(AttemptRevision, &Run) -> bool,
        update_times: bool,
    ) -> Option<event::Result> {
        let mut timer = self
            .timer
            .write()
            .expect("timer lock should not be poisoned");
        if !accepts(self.attempt_revision(&timer), timer.run()) {
            return None;
        }

        let result = timer.reset(update_times);
        if let Ok(event) = result {
            // Capture the upload before a save or document replacement can
            // change which run the successful reset belongs to.
            self.handle_event(event, &timer);
        }
        Some(result)
    }

    /// A split or pause invalidates an earlier timing decision even if the
    /// cursor subsequently returns to the same segment. Game-clock ticks and
    /// display-variable updates can run every frame while a dialog is open.
    /// Neither changes the recorded split times used by that decision.
    fn handle_event(&self, event: event::Event, timer: &Timer) {
        use event::Event;
        if matches!(
            event,
            Event::Started
                | Event::Splitted
                | Event::Finished
                | Event::SplitUndone
                | Event::SplitSkipped
                | Event::Paused
                | Event::Resumed
                | Event::PausesUndone
                | Event::PausesUndoneAndResumed
                | Event::Reset
        ) {
            self.attempt_changes.fetch_add(1, Ordering::Relaxed);
        }
        (self.observe_event)(event, timer);
    }

    /// The UI thread owns the single splits editor. Taking its snapshot and
    /// stopping new attempts under the timer lock orders opening the editor
    /// against every producer, including callbacks already waiting to start.
    pub fn begin_splits_edit(&self) -> Option<SplitsEditSession> {
        let timer = self
            .timer
            .read()
            .expect("timer lock should not be poisoned");
        if timer.current_phase() != TimerPhase::NotRunning
            || self.editing_splits.0.swap(true, Ordering::Relaxed)
        {
            return None;
        }

        Some(SplitsEditSession {
            run: timer.run().clone(),
            guard: AttemptStartGuard(self.editing_splits.clone()),
        })
    }

    pub fn editing_splits(&self) -> bool {
        self.editing_splits.is_blocked()
    }

    fn attempt_command(&self, action: fn(&mut Timer) -> event::Result) -> Ready<event::Result> {
        // Reject a start even if it would otherwise wait for the editor's final
        // write. Recheck under the lock for the opposite race with opening it.
        if self.editing_splits() {
            return ready(Err(event::Error::Busy));
        }
        self.ready_timer_command(|timer| {
            if self.editing_splits() {
                Err(event::Error::Busy)
            } else {
                action(timer)
            }
        })
    }

    /// Share timer, queue and integration state while applying an independent
    /// producer gate. The hotkey facility gets this clone; auto splitters retain
    /// the original sink so editing preferences cannot stop their time updates.
    pub fn with_hotkey_blocker(&self, blocker: MainWindowCommandBlocker) -> Self {
        let mut sink = self.clone();
        sink.command_blocker = blocker;
        sink
    }

    /// A separately gated sink for a candidate runtime. Its lifetime is
    /// independent of producer blocking: closing an editor must not inadvertently
    /// enable a module whose background compilation was cancelled.
    pub fn deferred(&self) -> (Self, MainWindowCommandBlocker) {
        let blocker = MainWindowCommandBlocker::default();
        blocker.set_blocked(true);
        let mut sink = self.clone();
        sink.activation_blocker = Some(blocker.clone());
        (sink, blocker)
    }

    fn is_blocked(&self) -> bool {
        self.command_blocker.is_blocked()
            || self
                .activation_blocker
                .as_ref()
                .is_some_and(MainWindowCommandBlocker::is_blocked)
    }

    fn ready_timer_command(
        &self,
        action: impl FnOnce(&mut Timer) -> event::Result,
    ) -> Ready<event::Result> {
        // CommandSink futures are allowed to be dropped immediately by callers
        // such as hotkeys or the auto splitter. The timer mutation therefore
        // needs to happen before we hand the future back, otherwise dropping
        // the future would silently drop the command as well.
        let result = if self.is_blocked() {
            Err(event::Error::Busy)
        } else {
            let mut timer = self.timer.write().unwrap();

            // A hotkey callback may already be waiting for the timer when its
            // registrations are disabled. Recheck that producer's gate after
            // waiting; the auto-splitter sink has no hotkey suspension gate.
            if self.is_blocked() {
                return ready(Err(event::Error::Busy));
            }

            let result = action(&mut timer);

            if let Ok(event) = result {
                self.handle_event(event, &timer);
            }

            result
        };

        // This wake may synchronously inspect the timer in injected hosts.
        // The write guard above must be gone before notifying the UI, and a
        // failed/blocked command must not revive an otherwise idle timer.
        if result.is_ok() {
            self.pending_commands.notify_timer_changed();
        }

        ready(result)
    }

    fn ready_pending_command(
        &self,
        command: PendingMainWindowCommand,
        event: event::Event,
    ) -> Ready<event::Result> {
        let result = if self.is_blocked() {
            Err(event::Error::Busy)
        } else {
            self.pending_commands
                .push_from(command, Some(self.command_blocker.clone()));
            Ok(event)
        };

        ready(result)
    }
}

impl CommandSink for MainWindowCommandSink {
    fn start(&self) -> impl Future<Output = event::Result> + 'static {
        self.attempt_command(Timer::start)
    }

    fn split(&self) -> impl Future<Output = event::Result> + 'static {
        self.ready_timer_command(Timer::split)
    }

    fn split_or_start(&self) -> impl Future<Output = event::Result> + 'static {
        self.attempt_command(Timer::split_or_start)
    }

    fn reset(&self, save_attempt: Option<bool>) -> impl Future<Output = event::Result> + 'static {
        let (completion, result) = ResetRequestCompletion::pair();

        if self.is_blocked() {
            completion.complete(Err(event::Error::Busy));
        } else {
            // Reset has to go back through the app workflow so dialogs such as
            // "Update Times?" can run before the timer is actually modified.
            self.pending_commands.push_from(
                PendingMainWindowCommand::Reset {
                    save_attempt,
                    completion,
                },
                Some(self.command_blocker.clone()),
            );
        }

        result
    }

    fn undo_split(&self) -> impl Future<Output = event::Result> + 'static {
        self.ready_timer_command(Timer::undo_split)
    }

    fn skip_split(&self) -> impl Future<Output = event::Result> + 'static {
        self.ready_timer_command(Timer::skip_split)
    }

    fn toggle_pause_or_start(&self) -> impl Future<Output = event::Result> + 'static {
        self.attempt_command(Timer::toggle_pause_or_start)
    }

    fn pause(&self) -> impl Future<Output = event::Result> + 'static {
        self.ready_timer_command(Timer::pause)
    }

    fn resume(&self) -> impl Future<Output = event::Result> + 'static {
        self.ready_timer_command(Timer::resume)
    }

    fn undo_all_pauses(&self) -> impl Future<Output = event::Result> + 'static {
        self.ready_timer_command(Timer::undo_all_pauses)
    }

    fn switch_to_previous_comparison(&self) -> impl Future<Output = event::Result> + 'static {
        // Comparison and timing-method changes also flow through the app so the
        // config stays in sync no matter whether they came from a menu or a hotkey.
        self.ready_pending_command(
            PendingMainWindowCommand::PreviousComparison,
            event::Event::ComparisonChanged,
        )
    }

    fn switch_to_next_comparison(&self) -> impl Future<Output = event::Result> + 'static {
        self.ready_pending_command(
            PendingMainWindowCommand::NextComparison,
            event::Event::ComparisonChanged,
        )
    }

    fn set_current_comparison(
        &self,
        comparison: Cow<str>,
    ) -> impl Future<Output = event::Result> + 'static {
        // The name belongs to a particular run. Only the UI thread that
        // applies queued commands knows whether it is still valid at delivery.
        // Enqueue before returning, even when a menu drops the future.
        let reply = if self.is_blocked() {
            None
        } else {
            let (completion, reply) = oneshot::channel();
            self.pending_commands.push_from(
                PendingMainWindowCommand::SetComparison {
                    name: comparison.into_owned(),
                    completion,
                },
                Some(self.command_blocker.clone()),
            );
            Some(reply)
        };

        async move {
            match reply {
                Some(reply) => reply.await.unwrap_or(Err(event::Error::Unsupported)),
                None => Err(event::Error::Busy),
            }
        }
    }

    fn toggle_timing_method(&self) -> impl Future<Output = event::Result> + 'static {
        self.ready_pending_command(
            PendingMainWindowCommand::ToggleTimingMethod,
            event::Event::TimingMethodChanged,
        )
    }

    fn set_current_timing_method(
        &self,
        method: TimingMethod,
    ) -> impl Future<Output = event::Result> + 'static {
        self.ready_pending_command(
            PendingMainWindowCommand::SetTimingMethod(method),
            event::Event::TimingMethodChanged,
        )
    }

    fn initialize_game_time(&self) -> impl Future<Output = event::Result> + 'static {
        self.ready_timer_command(Timer::initialize_game_time)
    }

    fn set_game_time(&self, time: TimeSpan) -> impl Future<Output = event::Result> + 'static {
        self.ready_timer_command(|timer| timer.set_game_time(time))
    }

    fn pause_game_time(&self) -> impl Future<Output = event::Result> + 'static {
        self.ready_timer_command(Timer::pause_game_time)
    }

    fn resume_game_time(&self) -> impl Future<Output = event::Result> + 'static {
        self.ready_timer_command(Timer::resume_game_time)
    }

    fn set_loading_times(&self, time: TimeSpan) -> impl Future<Output = event::Result> + 'static {
        self.ready_timer_command(|timer| timer.set_loading_times(time))
    }

    fn set_custom_variable(
        &self,
        name: Cow<str>,
        value: Cow<str>,
    ) -> impl Future<Output = event::Result> + 'static {
        let name = name.into_owned();
        let value = value.into_owned();
        self.ready_timer_command(|timer| {
            timer.set_custom_variable(name, value);
            Ok(event::Event::CustomVariableSet)
        })
    }

    fn set_auto_splitter_settings(
        &self,
        settings: StoredAutoSplitterSettings,
    ) -> impl Future<Output = event::Result> + 'static {
        self.ready_timer_command(move |timer| {
            timer.set_stored_auto_splitter_settings(&settings);
            Ok(event::Event::AutoSplitterSettingsChanged)
        })
    }
}

impl TimerQuery for MainWindowCommandSink {
    type Guard<'a> = RwLockReadGuard<'a, Timer>;

    fn get_timer(&self) -> Self::Guard<'_> {
        self.timer
            .read()
            .expect("timer lock should not be poisoned")
    }
}

#[cfg(test)]
mod tests {
    use crate::timer_command_sink::*;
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
}
