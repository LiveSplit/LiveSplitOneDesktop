//! Deadline selection, due content/caret updates and readiness rearming.
//!
//! The runner supplies its live collections and application callbacks; presenters
//! own native permits and rendering lives separately. Deadline wakes never replace
//! native readiness. Keep callback order, snapshots of due content and idle behavior
//! intact while coordinating these independently owned services on the UI thread.

use std::time::Instant;
use winit::event_loop::ActiveEventLoop;

use crate::{
    application::{
        Application, GuiResult, Runner, WindowKey, content_dispatch, frame_clock::FrameClock,
    },
    widgets::WidgetEvent,
};

impl<A: Application> Runner<A> {
    fn next_window_deadline(&self, key: WindowKey, now: Instant) -> Option<Instant> {
        let request = content_dispatch::frame_request(&self.app, key);
        FrameClock::window_deadline(
            request,
            self.windows
                .get(&key)
                .and_then(|window| window.animation_deadline(request.animation, now)),
            if content_dispatch::ime_allowed(&self.app, key) {
                self.windows
                    .get(&key)
                    .map(|window| window.next_caret_toggle_at(now))
            } else {
                None
            },
        )
    }

    fn next_popup_deadline(&self, now: Instant) -> Option<Instant> {
        self.popups
            .iter()
            .filter(|popup| popup.popup.ime_allowed())
            .map(|popup| popup.window_state.next_caret_toggle_at(now))
            .min()
    }

    pub(crate) fn sync_control_flow(&self, event_loop: &dyn ActiveEventLoop, now: Instant) {
        let deadlines = self
            .windows
            .keys()
            .copied()
            .filter_map(|key| self.next_window_deadline(key, now))
            .chain(self.next_popup_deadline(now));

        event_loop.set_control_flow(self.frame_clock.control_flow(deadlines));
    }

    pub(crate) fn process_due_updates(
        &mut self,
        event_loop: &dyn ActiveEventLoop,
    ) -> GuiResult<()> {
        self.process_pending_popup_focus_updates();

        let now = Instant::now();
        let frame_windows = self
            .windows
            .iter()
            .filter_map(|(&key, state)| {
                content_dispatch::frame_request(&self.app, key)
                    .deadline
                    .filter(|deadline| *deadline <= now)
                    .map(|_| (key, state.window.clone()))
            })
            .collect::<Vec<_>>();
        let mut frame_changed = false;

        for (key, window) in frame_windows {
            if content_dispatch::dispatch_window_event(
                &mut self.app,
                key,
                WidgetEvent::Frame {
                    now,
                    window: window.as_ref(),
                },
            ) {
                frame_changed = true;
                self.request_window_redraw(key);
            }
        }

        if frame_changed {
            self.sync_windows(event_loop)?;
            self.apply_global_redraw_requests();
        }

        self.request_due_caret_redraws(Instant::now());

        for (&key, window) in self.windows.iter_mut() {
            let request = content_dispatch::frame_request(&self.app, key);

            if request.animation
                && window.can_render()
                && window
                    .animation_deadline(true, now)
                    .is_none_or(|deadline| deadline <= now)
            {
                window.redraw_pending.set(true);
            }

            window.queue_ready_redraw()?;
        }

        for popup in self.popups.iter_mut() {
            popup.window_state.queue_ready_redraw()?;
        }

        Ok(())
    }

    fn request_due_caret_redraws(&self, now: Instant) {
        for (&key, window) in self.windows.iter() {
            if !content_dispatch::ime_allowed(&self.app, key) {
                continue;
            }

            if window.frame_clock.caret_changed_at(now) {
                self.request_window_redraw(key);
            }
        }

        for popup in self.popups.iter() {
            if popup.popup.ime_allowed() && popup.window_state.frame_clock.caret_changed_at(now) {
                popup.window_state.request_redraw();
            }
        }
    }
}
