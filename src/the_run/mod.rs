//! Capture timer events synchronously, then send them on the existing GUI
//! runtime. Reading the timer later in an async task would pair an old event
//! with a newer split (or even a different run).

use livesplit_core::{Timer, TimerPhase, event::Event, networking::therun_gg::Client};
use livesplit_gui::{BackgroundExecutor, BackgroundTask, diagnostics};
use serde::{Deserialize, Deserializer, Serialize};
use std::{
    future::Future,
    pin::Pin,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{sync::mpsc, time};

#[derive(Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct TheRunSettings {
    /// Treat YAML null (including plain `null` and `~`) as no upload key.
    /// This deliberately normalizes null spellings to an empty key; quoted
    /// spellings remain literal user content. An empty hand-edited value must
    /// not send the whole preferences file into recovery.
    #[serde(deserialize_with = "empty_when_null")]
    pub upload_key: String,
    pub live_tracking: bool,
    pub stats_uploading: bool,
}

impl Default for TheRunSettings {
    fn default() -> Self {
        // Match the web app: entering a key enables both features; an empty
        // key disables the integration without losing the toggle preferences.
        Self {
            upload_key: String::new(),
            live_tracking: true,
            stats_uploading: true,
        }
    }
}

fn empty_when_null<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    Option::<String>::deserialize(deserializer).map(Option::unwrap_or_default)
}

type Request = Pin<Box<dyn Future<Output = ()> + Send>>;

struct Active {
    client: Client,
    settings: TheRunSettings,
    sender: mpsc::UnboundedSender<Request>,
}

#[derive(Default)]
struct State {
    active: Option<Active>,
    worker: Option<BackgroundTask<()>>,
}

#[derive(Clone, Default)]
pub struct TheRunIntegration(Arc<Mutex<State>>);

impl TheRunIntegration {
    pub fn configure(&self, settings: TheRunSettings, executor: &BackgroundExecutor) {
        let mut state = self.0.lock().unwrap();

        if settings.upload_key.len() != 36 || !(settings.live_tracking || settings.stats_uploading)
        {
            // Dropping the worker aborts outstanding requests and drops queued
            // payloads. A removed/replaced key must not keep uploading later.
            state.active = None;
            state.worker = None;
            return;
        }

        if let Some(active) = &mut state.active
            && active.settings.upload_key == settings.upload_key
        {
            // Other general settings also apply through this path. Preserve
            // the client's pause bookkeeping when the key did not change.
            active
                .client
                .set_live_tracking_enabled(settings.live_tracking);
            active
                .client
                .set_stats_uploading_enabled(settings.stats_uploading);
            active.settings = settings;
            return;
        }

        let (sender, mut receiver) = mpsc::unbounded_channel::<Request>();
        state.worker = Some(executor.spawn(async move {
            // Serialize deliveries so a slow start/pause request cannot arrive
            // after a newer reset. A stalled service must not block all future
            // events indefinitely. Core owns the HTTP protocol and error policy.
            while let Some(request) = receiver.recv().await {
                if time::timeout(Duration::from_secs(30), request)
                    .await
                    .is_err()
                {
                    diagnostics::report(format_args!("therun.gg request timed out"));
                }
            }
        }));
        state.active = Some(Active {
            client: Client::new(
                settings.upload_key.clone(),
                settings.live_tracking,
                settings.stats_uploading,
            ),
            settings,
            sender,
        });
    }

    /// Caller holds the timer write lock, which preserves the order of events
    /// from menus, hotkeys and the auto splitter. Core copies only the payload
    /// it needs; neither a timer guard nor a cloned Run enters the async queue.
    pub fn handle_event(&self, event: Event, timer: &Timer) {
        // Auto splitters can set game time many times a second. These events do
        // not trigger uploads, so avoid even taking the integration lock.
        if !matches!(
            event,
            Event::Started
                | Event::Splitted
                | Event::Finished
                | Event::Reset
                | Event::Paused
                | Event::Resumed
                | Event::SplitSkipped
                | Event::SplitUndone
                | Event::PausesUndone
                | Event::PausesUndoneAndResumed
        ) {
            return;
        }

        let mut state = self.0.lock().unwrap();
        let Some(active) = &mut state.active else {
            return;
        };

        if let Some(request) = prepare_request(&mut active.client, &active.settings, event, timer)
            && active.sender.send(request).is_err()
        {
            // Do not format the rejected request: it can contain the upload
            // key or run data. A stopped integration must not stop timing.
            diagnostics::report(format_args!(
                "Cannot queue therun.gg request: worker stopped"
            ));
        }
    }
}

fn prepare_request(
    client: &mut Client,
    settings: &TheRunSettings,
    event: Event,
    timer: &Timer,
) -> Option<Request> {
    // The pinned core revision returns early for all non-reset events when
    // live tracking is off, including Finished. Treat a finished stats-only
    // upload as Reset for dispatch purposes, while retaining the actual Ended
    // snapshot. Live tracking stays disabled, so no false reset is published.
    let event = if event == Event::Finished
        && !settings.live_tracking
        && timer.current_phase() == TimerPhase::Ended
    {
        Event::Reset
    } else {
        event
    };
    client
        .handle_event(event, &timer.snapshot())
        .map(|request| Box::pin(request) as Request)
}

#[cfg(test)]
mod tests {
    use crate::{
        config::Config,
        the_run::*,
        timer_command_sink::{
            MainWindowCommandBlocker, MainWindowCommandSink, PendingMainWindowCommandQueue,
        },
    };

    use livesplit_core::{Run, Segment, TimeSpan, event::CommandSink};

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

    // Keep real core payload construction in these tests, but never poll its
    // request futures: validation must not publish fake runs to the service.
    fn capture(
        integration: &TheRunIntegration,
        settings: TheRunSettings,
    ) -> mpsc::UnboundedReceiver<Request> {
        let (sender, receiver) = mpsc::unbounded_channel();
        integration.0.lock().unwrap().active = Some(Active {
            client: Client::new(
                settings.upload_key.clone(),
                settings.live_tracking,
                settings.stats_uploading,
            ),
            settings,
            sender,
        });
        receiver
    }

    #[test]
    fn commands_notify_even_when_their_futures_are_dropped_and_failures_do_not() {
        let timer = timer().into_shared();
        let blocker = MainWindowCommandBlocker::default();

        let sink = MainWindowCommandSink::new(
            timer.clone(),
            PendingMainWindowCommandQueue::default(),
            blocker.clone(),
        );

        let mut requests = capture(sink.the_run(), settings(true, false));
        blocker.set_blocked(true);
        drop(sink.start());
        assert!(requests.try_recv().is_err());
        blocker.set_blocked(false);
        drop(sink.start());
        assert!(requests.try_recv().is_ok());
        drop(sink.start()); // Already running: no event and no duplicate upload.
        drop(sink.initialize_game_time());
        drop(sink.set_game_time(TimeSpan::from_seconds(1.0)));
        assert!(requests.try_recv().is_err());
        drop(sink.pause());
        drop(sink.resume());
        drop(sink.split());
        drop(sink.undo_split());
        drop(sink.skip_split());
        drop(sink.split());

        for _ in 0..6 {
            assert!(requests.try_recv().is_ok());
        }

        assert_eq!(timer.read().unwrap().current_phase(), TimerPhase::Ended);
        drop(sink.split());
        assert!(requests.try_recv().is_err());
    }

    #[test]
    fn stats_only_uploads_finished_attempts_and_resets() {
        let settings = settings(false, true);
        let mut client = Client::new(settings.upload_key.clone(), false, true);
        let mut timer = timer();
        let event = timer.start().unwrap();
        assert!(prepare_request(&mut client, &settings, event, &timer).is_none());
        let event = timer.split().unwrap();
        assert!(prepare_request(&mut client, &settings, event, &timer).is_none());
        let event = timer.split().unwrap();
        assert_eq!(event, Event::Finished);
        assert!(prepare_request(&mut client, &settings, event, &timer).is_some());
        let event = timer.reset(true).unwrap();
        assert!(prepare_request(&mut client, &settings, event, &timer).is_some());
        assert_eq!(timer.run().attempt_history().len(), 1);
    }

    #[test]
    fn incomplete_runs_and_invalid_keys_never_produce_requests() {
        let mut timer = timer();
        timer.start().unwrap();
        let mut settings = settings(true, true);
        settings.upload_key.clear();
        let mut client = Client::new(settings.upload_key.clone(), true, true);
        assert!(prepare_request(&mut client, &settings, Event::Started, &timer).is_none());
        settings.upload_key = self::settings(true, true).upload_key;
        let mut client = Client::new(settings.upload_key.clone(), true, true);
        let mut run = Run::new();
        run.push_segment(Segment::new("Unnamed game/category"));
        let mut timer = Timer::new(run).unwrap();
        timer.start().unwrap();
        assert!(prepare_request(&mut client, &settings, Event::Started, &timer).is_none());
    }

    #[test]
    fn old_configs_default_to_disabled_and_saved_preferences_round_trip() {
        let mut config: Config =
            serde_saphyr::from_str("general:\n  save-on-reset: true\n").unwrap();
        let defaults = config.the_run_settings();
        assert!(defaults.upload_key.is_empty());
        assert!(defaults.live_tracking && defaults.stats_uploading);
        config.set_the_run_settings(settings(false, true));
        let yaml = serde_saphyr::to_string(&config).unwrap();
        let reloaded: Config = serde_saphyr::from_str(&yaml).unwrap();
        let saved = reloaded.the_run_settings();
        assert_eq!(saved.upload_key, settings(false, true).upload_key);
        assert!(!saved.live_tracking);
        assert!(saved.stats_uploading);
    }
}
