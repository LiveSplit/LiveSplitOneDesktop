//! Runner redraw requests, deadline selection and frame dispatch.
//!
//! Per-window state/presenters admit frames; application animation is sampled after
//! admission. The deadline worker remains separate from native readiness. This module
//! preserves the existing allocation, rearming and idle behavior and does not own
//! native windows or change the order of application synchronization callbacks.

use crate::application::content_dispatch;
use crate::widgets::WidgetEvent;

use std::time::Instant;
use winit::{dpi::LogicalSize, event_loop::ActiveEventLoop, window::WindowId};

use super::super::{Application, GuiResult, Runner, WindowKey};
use crate::platform::pacing::frame_control_flow;

impl<A: Application> Runner<A> {
    pub(super) fn request_window_redraw(&self, key: WindowKey) {
        if let Some(window) = self.windows.get(&key) {
            window.request_redraw();
        }
    }

    pub(super) fn request_popup_redraw(&self, window_id: WindowId) {
        if let Some(popup) = self.popups.iter().find(|popup| popup.id() == window_id) {
            popup.window_state.request_redraw();
        }
    }

    pub(super) fn request_any_window_redraw_by_id(&self, window_id: WindowId) {
        if let Some(key) = self.windows.key_for_native(window_id) {
            self.request_window_redraw(key);
        } else {
            self.request_popup_redraw(window_id);
        }
    }

    pub(super) fn request_all_window_redraws(&self) {
        for key in self.windows.keys().copied() {
            self.request_window_redraw(key);
        }
        for popup in self.popups.iter() {
            popup.window_state.request_redraw();
        }
    }

    pub(super) fn apply_global_redraw_requests(&mut self) {
        let needs_redraw = self.app.take_global_redraw_request();
        if needs_redraw {
            self.request_all_window_redraws();
        }
    }

    fn next_window_deadline(&self, key: WindowKey, now: Instant) -> Option<Instant> {
        let request = content_dispatch::frame_request(&self.app, key);
        min_instant(
            min_instant(
                request.deadline,
                self.windows
                    .get(&key)
                    .and_then(|window| window.animation_deadline(request.animation, now)),
            ),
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

    pub(super) fn sync_control_flow(&self, event_loop: &dyn ActiveEventLoop, now: Instant) {
        let next_deadline = self
            .windows
            .keys()
            .copied()
            .filter_map(|key| self.next_window_deadline(key, now))
            .chain(self.next_popup_deadline(now))
            .min();

        self.frame_wake_scheduler.schedule(next_deadline);

        event_loop.set_control_flow(frame_control_flow(next_deadline));
    }

    pub(super) fn process_due_updates(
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
            if window
                .last_rendered_caret_visible
                .is_some_and(|last| last != window.caret_is_visible_at(now))
            {
                self.request_window_redraw(key);
            }
        }

        for popup in self.popups.iter() {
            if popup.popup.ime_allowed()
                && popup
                    .window_state
                    .last_rendered_caret_visible
                    .is_some_and(|last| last != popup.window_state.caret_is_visible_at(now))
            {
                popup.window_state.request_redraw();
            }
        }
    }

    pub(super) fn render_window(&mut self, key: WindowKey) -> GuiResult<()> {
        let Some(window) = self.windows.get_mut(&key) else {
            return Ok(());
        };
        if !window.begin_redraw()? {
            return Ok(());
        }
        // Sample animation time only after DXGI has admitted the frame. A fixed
        // timer (or an update before the wait) would cap refresh rate or increase
        // the age of the input/animation state that reaches the display.
        if content_dispatch::frame_request(&self.app, key).animation {
            content_dispatch::dispatch_window_event(
                &mut self.app,
                key,
                WidgetEvent::Frame {
                    now: Instant::now(),
                    window: window.window.as_ref(),
                },
            );
        }
        let app = &mut self.app;
        let fonts = self.fonts.clone();
        let Some(window) = self.windows.get_mut(&key) else {
            return Ok(());
        };
        let pointer_position = window.current_cursor_position;
        let requested_size = window.render(|canvas, width, height, caret_visible| {
            content_dispatch::render(
                app,
                key,
                canvas,
                &fonts,
                width,
                height,
                crate::widgets::RenderState {
                    caret_visible,
                    pointer_position,
                },
            )
        })?;

        if let Some(requested_size) = requested_size
            && self.request_window_inner_size(key, requested_size)?
        {
            return Ok(());
        }

        self.sync_ime_allowed_for(key);
        self.sync_ime_cursor_area_for(key);
        self.sync_cursor_icon_for(key);
        self.sync_accessibility_for(key);
        Ok(())
    }

    fn request_window_inner_size(
        &mut self,
        key: WindowKey,
        requested_size: LogicalSize<f64>,
    ) -> GuiResult<bool> {
        if !requested_size.width.is_finite()
            || !requested_size.height.is_finite()
            || requested_size.width <= 0.0
            || requested_size.height <= 0.0
        {
            return Ok(false);
        }

        let Some(window) = self.windows.get_mut(&key) else {
            return Ok(false);
        };

        let current_width = window.size.0 as f64 / window.scale_factor;
        let current_height = window.size.1 as f64 / window.scale_factor;
        if (current_width - requested_size.width).abs() < 0.5
            && (current_height - requested_size.height).abs() < 0.5
        {
            return Ok(false);
        }

        if let Some(size) = window.window.request_surface_size(requested_size.into()) {
            window.resize_render_targets(size.width, size.height)?;
            content_dispatch::resized(
                &mut self.app,
                key,
                LogicalSize::new(
                    size.width as f64 / window.scale_factor,
                    size.height as f64 / window.scale_factor,
                ),
                window.scale_factor,
            );
            window.request_redraw();
        }

        Ok(true)
    }

    pub(super) fn render_popup(&mut self, window_id: WindowId) -> GuiResult<()> {
        let Some(popup) = self.popups.iter_mut().find(|popup| popup.id() == window_id) else {
            return Ok(());
        };
        if !popup.window_state.begin_redraw()? {
            return Ok(());
        }
        let fonts = self.fonts.clone();
        let pre_update =
            if let Some(popup) = self.popups.iter_mut().find(|popup| popup.id() == window_id) {
                popup.popup.prepare_render()
            } else {
                return Ok(());
            };
        self.apply_popup_update(window_id, pre_update);

        let Some(popup) = self.popups.iter_mut().find(|popup| popup.id() == window_id) else {
            return Ok(());
        };

        popup
            .window_state
            .render(|canvas, width, height, caret_visible| {
                popup
                    .popup
                    .render(
                        canvas,
                        &fonts,
                        width,
                        height,
                        caret_visible,
                        crate::popup_runtime::PopupPaintInputs {
                            appearance: self.appearance.get(),
                            text_input_menu_labels: &self.text_input_menu_labels,
                        },
                    )
                    .map(|()| None)
            })?;

        self.sync_popup_ime_allowed(window_id);
        self.sync_popup_ime_cursor_area(window_id);
        self.sync_popup_cursor_icon(window_id);
        Ok(())
    }
}

fn min_instant(left: Option<Instant>, right: Option<Instant>) -> Option<Instant> {
    match (left, right) {
        (Some(left), Some(right)) => Some(left.min(right)),
        (Some(left), None) => Some(left),
        (None, Some(right)) => Some(right),
        (None, None) => None,
    }
}
