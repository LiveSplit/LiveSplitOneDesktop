//! Captures therun.gg payloads under the timer lock so each reflects the event
//! that produced it. One configured upload key owns the clients, queue and
//! worker. The delivery module schedules HTTP without borrowing the timer.

mod delivery;
#[cfg(test)]
mod tests;

use crate::the_run::delivery::Queue;
use livesplit_core::{Timer, TimerPhase, event::Event, networking::therun_gg::Client};
use livesplit_gui::BackgroundExecutor;
use serde::{Deserialize, Deserializer, Serialize};
use std::sync::{Arc, Mutex};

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

/// Length of a therun.gg upload key as accepted by the core client.
const UPLOAD_KEY_LENGTH: usize = 36;

struct Active {
    // Drop the delivery owner first so key replacement revokes any in-flight
    // request before releasing the clients that captured it.
    queue: Queue,
    settings: TheRunSettings,
    live: Client,
    stats: Option<Client>,
}

impl Active {
    fn new(settings: TheRunSettings, executor: &BackgroundExecutor) -> Self {
        // Each core client captures one independently revocable kind of data.
        // In particular, a reset may prepare both a live update and a full file.
        // No queued future is allowed to perform the other feature's upload.
        let live = Client::new(settings.upload_key.clone(), settings.live_tracking, false);
        let stats = Self::stats_client(&settings);
        Self {
            queue: Queue::new(executor),
            settings,
            live,
            stats,
        }
    }

    fn stats_client(settings: &TheRunSettings) -> Option<Client> {
        settings
            .stats_uploading
            .then(|| Client::new(settings.upload_key.clone(), false, true))
    }

    fn configure(&mut self, settings: TheRunSettings) {
        if self.settings == settings {
            return;
        }

        self.queue
            .restrict(settings.live_tracking, settings.stats_uploading);

        // The live client also observes pauses while tracking is disabled.
        // Re-enabling with the same key keeps its timing bookkeeping intact.
        self.live.set_live_tracking_enabled(settings.live_tracking);
        if settings.stats_uploading != self.settings.stats_uploading {
            self.stats = Self::stats_client(&settings);
        }

        self.settings = settings;
    }

    fn capture(&mut self, event: Event, timer: &Timer) {
        let snapshot = timer.snapshot();
        if let Some(request) = self.live.handle_event(event, &snapshot)
            && self.settings.live_tracking
        {
            self.queue.live(request);
        }

        if let Some(stats) = &mut self.stats
            && matches!(event, Event::Reset | Event::Finished)
        {
            // Core's stats-only client accepts Reset for file dispatch. Its
            // Finished path currently returns early when live tracking is off.
            // Preserve the actual ended snapshot when uploading that file.
            let event = if event == Event::Finished && snapshot.current_phase() == TimerPhase::Ended
            {
                Event::Reset
            } else {
                event
            };
            self.queue.stats(|| stats.handle_event(event, &snapshot));
        }
    }
}

/// Timer command producers share one ordered stream and one current upload key.
#[derive(Clone, Default)]
pub struct TheRunIntegration(Arc<Mutex<Option<Active>>>);

impl TheRunIntegration {
    /// Apply a consent change before accepting further events. Removing or
    /// replacing a key retires all transfers associated with that key.
    pub fn configure(&self, settings: TheRunSettings, executor: &BackgroundExecutor) {
        let mut active = self
            .0
            .lock()
            .expect("integration lock should not be poisoned");
        if settings.upload_key.len() != UPLOAD_KEY_LENGTH
            || !(settings.live_tracking || settings.stats_uploading)
        {
            *active = None;
        } else if let Some(current) = active.as_mut()
            && current.settings.upload_key == settings.upload_key
        {
            current.configure(settings);
        } else {
            // Revoke the old key before a new worker can accept timer events.
            *active = None;
            *active = Some(Active::new(settings, executor));
        }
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

        if let Some(active) = self
            .0
            .lock()
            .expect("integration lock should not be poisoned")
            .as_mut()
        {
            active.capture(event, timer);
        }
    }
}
