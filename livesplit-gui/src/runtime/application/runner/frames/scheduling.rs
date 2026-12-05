//! Deadline selection, due content/caret updates and readiness rearming.
//!
//! The runner supplies its live collections and application callbacks; presenters
//! own native permits and rendering lives separately. Deadline wakes never replace
//! native readiness. Keep callback order, snapshots of due content and idle behavior
//! intact while coordinating these independently owned services on the UI thread.

use crate::{
    WindowKey,
    platform::{backend::EventLoop, windowing::EventLoopOps},
    runtime::application::{
        Application, GuiResult, Runner, content_dispatch, frame_clock::FrameClock,
    },
    widgets::Event,
};
use std::time::Instant;

impl<A: Application> Runner<A> {
    fn next_window_deadline(&self, key: WindowKey, now: Instant) -> Option<Instant> {
        let window = self.windows.get(&key)?;
        let request = content_dispatch::frame_request(&self.app, key).merge(
            crate::FrameRequest::deadline(window.label_tooltip.deadline()),
        );
        FrameClock::window_deadline(
            request,
            window.animation_deadline(request.needs_frame(), now),
            if self.focused_window == Some(window.id())
                && !window.text_editor.active()
                && content_dispatch::ime_allowed(&self.app, key)
            {
                window.next_caret_toggle_at(now)
            } else {
                None
            },
        )
    }

    fn next_popup_deadline(&self, now: Instant) -> Option<Instant> {
        self.popups
            .iter()
            .flat_map(|popup| {
                let request = popup.popup.frame_request();
                request
                    .deadline
                    .into_iter()
                    .chain(popup.window_state.label_tooltip.deadline())
                    .chain(
                        (popup.popup.ime_allowed() && !popup.window_state.text_editor.active())
                            .then(|| popup.window_state.next_caret_toggle_at(now))
                            .flatten(),
                    )
                    // Animating content (a wheel glide) is paced like a
                    // window's animation; idle popups add no deadline.
                    .chain(
                        popup
                            .window_state
                            .animation_deadline(request.needs_frame(), now),
                    )
            })
            .min()
    }

    pub(crate) fn sync_control_flow(&self, event_loop: &EventLoop, now: Instant) {
        let deadlines = self
            .windows
            .keys()
            .copied()
            .filter_map(|key| self.next_window_deadline(key, now))
            .chain(self.next_popup_deadline(now));

        event_loop.wait_until(self.frame_clock.wait_deadline(deadlines));
    }

    pub(crate) fn process_due_updates(&mut self, event_loop: &EventLoop) -> GuiResult<()> {
        self.process_pending_popup_focus_updates();

        let now = Instant::now();
        // Caption help only publishes popup commands. It needs no animation
        // or synthetic input to the application when the hover delay expires.
        let mut frame_changed = false;
        for window in self
            .windows
            .iter_mut()
            .map(|(_, window)| window)
            .chain(self.popups.iter_mut().map(|popup| &mut popup.window_state))
        {
            frame_changed |= window.label_tooltip.show_if_due(now, &window.window);
        }
        let frame_windows = self
            .windows
            .iter()
            .filter_map(|(&key, state)| {
                content_dispatch::frame_request(&self.app, key)
                    .deadline
                    .filter(|deadline| *deadline <= now)
                    .map(|_| (key, state.window.duplicate(), state.scroll_host.clone()))
            })
            .collect::<Vec<_>>();
        for (key, window, scroll_host) in frame_windows {
            if content_dispatch::dispatch_window_event(
                &mut self.app,
                key,
                Event::Frame {
                    now,
                    window: &window,
                    scroll: crate::ScrollFrame::new(&scroll_host),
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

        // Snapshot only due effects: applying an update may remove popup
        // descendants. Empty idle scans allocate nothing, and a consumed tooltip
        // deadline cannot keep waking the loop after its native window opens.
        let popup_updates = self
            .popups
            .iter_mut()
            .filter(|popup| {
                popup
                    .popup
                    .frame_request()
                    .deadline
                    .is_some_and(|at| at <= now)
            })
            .map(|popup| {
                (
                    popup.id(),
                    popup.popup.event(Event::Frame {
                        now,
                        window: &popup.window_state.window,
                        scroll: crate::ScrollFrame::new(&popup.window_state.scroll_host),
                    }),
                )
            })
            .collect::<Vec<_>>();
        let had_popup_updates = !popup_updates.is_empty();

        for (id, update) in popup_updates {
            self.apply_popup_update(id, update);
        }

        if had_popup_updates {
            self.sync_windows(event_loop)?;
            self.apply_global_redraw_requests();
        }

        self.request_due_caret_redraws(Instant::now());

        for (&key, window) in self.windows.iter_mut() {
            let request = content_dispatch::frame_request(&self.app, key);

            if request.needs_frame()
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
            // Mirror the window path above for animating popup content.
            if popup.popup.frame_request().needs_frame()
                && popup.window_state.can_render()
                && popup
                    .window_state
                    .animation_deadline(true, now)
                    .is_none_or(|deadline| deadline <= now)
            {
                popup.window_state.redraw_pending.set(true);
            }

            popup.window_state.queue_ready_redraw()?;
        }

        Ok(())
    }

    fn request_due_caret_redraws(&self, now: Instant) {
        for (&key, window) in self.windows.iter() {
            if self.focused_window != Some(window.id())
                || window.text_editor.active()
                || !content_dispatch::ime_allowed(&self.app, key)
            {
                continue;
            }

            if window.frame_clock.caret_changed_at(now) {
                self.request_window_redraw(key);
            }
        }

        for popup in self.popups.iter() {
            if popup.popup.ime_allowed()
                && !popup.window_state.text_editor.active()
                && popup.window_state.frame_clock.caret_changed_at(now)
            {
                popup.window_state.request_redraw();
            }
        }
    }
}
