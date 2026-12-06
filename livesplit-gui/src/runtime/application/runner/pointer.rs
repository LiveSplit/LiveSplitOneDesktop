//! Native pointer translation for ordinary windows and popups.
//!
//! Motion, leave and button events first update the receiving surface's
//! `WindowState`, which also converts their positions into logical units, and
//! wheel deltas are converted with its scale factor. This module then delivers
//! each event to the window's content or the popup. Dispatch keeps borrows
//! short because callbacks may close windows. Lifecycle reconciliation and
//! non-mouse admission stay with the native event handlers; caret, IME and
//! redraw effects retain their ordering.

use crate::{
    WindowId, WindowKey,
    interaction::events::{ElementState, MouseButton, MouseScrollDelta, ScrollSource, TouchPhase},
    runtime::application::{
        Application, PopupUpdate, Runner, WindowPresentation, content_dispatch,
    },
    widgets::Event,
};
use dpi::PhysicalPosition;

impl<A: Application> Runner<A> {
    /// Inspect the last painted captions on pointer entry and after repaint.
    /// A resize or edit under a stationary pointer can also change the help.
    pub(crate) fn refresh_window_label(&mut self, key: WindowKey) {
        let Some(state) = self.windows.get_mut(&key) else {
            return;
        };
        let Some(position) = state.current_cursor_position else {
            return;
        };
        if let Some(mut content) = self.app.content_mut(key) {
            state.label_tooltip.refresh(
                position,
                &self.fonts,
                &self.appearance.get().tooltip_style(),
                &self.popup_commands.producer(),
                |hit| content.inspect_label(hit),
            );
        }
    }

    pub(crate) fn refresh_popup_label(&mut self, id: WindowId) {
        let Some(popup) = self.popups.get_mut(id).filter(|p| p.popup.hosts_controls()) else {
            return;
        };
        let state = &mut popup.window_state;
        let Some(position) = state.current_cursor_position else {
            return;
        };
        state.label_tooltip.refresh(
            position,
            &self.fonts,
            &self.appearance.get().tooltip_style(),
            &self.popup_commands.producer(),
            |hit| {
                popup.popup.event(Event::InspectLabel(hit));
            },
        );
    }

    pub(crate) fn window_pointer_moved(&mut self, key: WindowKey, position: PhysicalPosition<f64>) {
        let moved = self
            .windows
            .get_mut(&key)
            .map(|state| (state.pointer_moved(position), state.window.duplicate()));

        if let Some((position, window)) = moved
            && content_dispatch::dispatch_window_event(
                &mut self.app,
                key,
                Event::CursorMoved {
                    position,
                    window: &window,
                },
            )
        {
            self.request_window_redraw(key);
        }

        self.refresh_window_label(key);
        self.sync_cursor_icon_for(key);
    }

    pub(crate) fn window_pointer_left(&mut self, key: WindowKey) {
        if let Some(window_state) = self.windows.get_mut(&key) {
            window_state.pointer_left();
        }

        if content_dispatch::dispatch_window_event(&mut self.app, key, Event::CursorLeft) {
            self.request_window_redraw(key);
        }

        self.sync_cursor_icon_for(key);
    }

    pub(crate) fn window_mouse_input(
        &mut self,
        key: WindowKey,
        state: ElementState,
        button: MouseButton,
        position: PhysicalPosition<f64>,
    ) {
        let pressed = self.windows.get_mut(&key).map(|window_state| {
            let (position, button) = window_state.pointer_button(state, button, position);
            let window = window_state.window.duplicate();
            (position, button, window_state.scale_factor, window)
        });

        if let Some((position, button, scale_factor, window)) = pressed
            && content_dispatch::dispatch_window_event(
                &mut self.app,
                key,
                Event::MouseInput {
                    position: Some(position),
                    state,
                    button,
                    window: &window,
                    click_settings: self.preferences.clicks(scale_factor),
                },
            )
        {
            if let Some(window) = self.windows.get_mut(&key) {
                window.reset_caret_blink();
            }

            self.sync_ime_allowed_for(key);
            self.request_window_redraw(key);
        }

        self.sync_cursor_icon_for(key);
    }

    pub(crate) fn window_mouse_wheel(
        &mut self,
        key: WindowKey,
        delta: MouseScrollDelta,
        phase: TouchPhase,
        source: ScrollSource,
    ) {
        // Content still receives the wheel when the window's state is gone,
        // with its delta unscaled.
        let delta = self
            .windows
            .get(&key)
            .map_or(delta, |window| window.logical_wheel_delta(delta));

        if content_dispatch::dispatch_window_event(
            &mut self.app,
            key,
            Event::MouseWheel {
                delta: &delta,
                phase,
                source,
            },
        ) {
            self.request_window_redraw(key);
        }
    }

    pub(crate) fn popup_pointer_moved(
        &mut self,
        popup_window_id: WindowId,
        position: PhysicalPosition<f64>,
    ) {
        self.refresh_menu_child_geometry(popup_window_id);
        let update = self
            .popups
            .get_mut(popup_window_id)
            .map(|popup| {
                let position = popup.window_state.pointer_moved(position);
                popup.popup.event(Event::CursorMoved {
                    position,
                    window: &popup.window_state.window,
                })
            })
            .unwrap_or_else(PopupUpdate::none);
        self.apply_popup_update(popup_window_id, update);
        self.refresh_popup_label(popup_window_id);
        self.sync_popup_cursor_icon(popup_window_id);
    }

    pub(crate) fn popup_pointer_left(&mut self, popup_window_id: WindowId) {
        let update = self
            .popups
            .get_mut(popup_window_id)
            .map(|popup| {
                popup.window_state.pointer_left();
                popup.popup.handle_cursor_left()
            })
            .unwrap_or_else(PopupUpdate::none);

        self.apply_popup_update(popup_window_id, update);
        self.sync_popup_cursor_icon(popup_window_id);
    }

    pub(crate) fn popup_mouse_input(
        &mut self,
        popup_window_id: WindowId,
        state: ElementState,
        button: MouseButton,
        position: PhysicalPosition<f64>,
    ) {
        let update = self
            .popups
            .get_mut(popup_window_id)
            .map(|popup| {
                let (position, button) = popup.window_state.pointer_button(state, button, position);
                popup.popup.event(Event::MouseInput {
                    state,
                    button,
                    position: Some(position),
                    window: &popup.window_state.window,
                    click_settings: self.preferences.clicks(popup.window_state.scale_factor),
                })
            })
            .unwrap_or_else(PopupUpdate::none);
        self.finish_popup_input_update(popup_window_id, update);
    }

    pub(crate) fn popup_mouse_wheel(
        &mut self,
        popup_window_id: WindowId,
        delta: MouseScrollDelta,
        phase: TouchPhase,
        source: ScrollSource,
    ) {
        let update = self
            .popups
            .get_mut(popup_window_id)
            .map(|popup| {
                let delta = popup.window_state.logical_wheel_delta(delta);
                popup.popup.handle_mouse_wheel(&delta, phase, source)
            })
            .unwrap_or_else(PopupUpdate::none);
        self.apply_popup_update(popup_window_id, update);
        self.sync_popup_cursor_icon(popup_window_id);
    }
}
