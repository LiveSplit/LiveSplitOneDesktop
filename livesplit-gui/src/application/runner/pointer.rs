//! Native pointer translation for ordinary windows and popups.
//!
//! Positions and pixel wheel deltas cross into logical units here; other wheel
//! units pass through unchanged. Dispatch keeps borrows short because callbacks
//! may close windows. Lifecycle reconciliation and non-mouse admission stay with
//! the native event handlers; caret, IME and redraw effects retain their ordering.

use crate::{
    WindowId, WindowKey,
    application::{Application, PopupUpdate, Runner, content_dispatch},
    graphics::Point,
    input::{ElementState, MouseButton, MouseScrollDelta, ScrollSource, TouchPhase},
    widgets::Event,
};
use dpi::PhysicalPosition;

impl<A: Application> Runner<A> {
    pub(crate) fn window_pointer_moved(&mut self, key: WindowKey, position: PhysicalPosition<f64>) {
        let scale_factor = self
            .windows
            .get(&key)
            .map_or(1.0, |window| window.scale_factor);
        let window = self
            .windows
            .get(&key)
            .map(|window| window.window.duplicate());
        let position = logical_position(position, scale_factor);

        if let Some(window_state) = self.windows.get_mut(&key) {
            window_state.current_cursor_position = Some(position);
        }

        if window.as_ref().is_some_and(|window| {
            content_dispatch::dispatch_window_event(
                &mut self.app,
                key,
                Event::CursorMoved { position, window },
            )
        }) {
            self.request_window_redraw(key);
        }

        self.sync_cursor_icon_for(key);
    }

    pub(crate) fn window_pointer_left(&mut self, key: WindowKey) {
        if let Some(window_state) = self.windows.get_mut(&key) {
            window_state.current_cursor_position = None;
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
        let scale_factor = self
            .windows
            .get(&key)
            .map_or(1.0, |window| window.scale_factor);
        let window = self
            .windows
            .get(&key)
            .map(|window| window.window.duplicate());
        let event_position = logical_position(position, scale_factor);

        let button = if let Some(window_state) = self.windows.get_mut(&key) {
            // Wayland may clear hover state with `PointerLeft` during compositor-managed
            // window moves, but the subsequent button press still contains valid
            // surface-local coordinates. Prefer the position carried by the button event
            // so clicks like "move the window, then right click" don't require an extra
            // motion event to rebuild the cache.
            window_state.current_cursor_position = Some(event_position);
            window_state.mouse_button(state, button)
        } else {
            button
        };

        let position = Some(event_position);

        if window.as_ref().is_some_and(|window| {
            content_dispatch::dispatch_window_event(
                &mut self.app,
                key,
                Event::MouseInput {
                    position,
                    state,
                    button,
                    window,
                    click_settings: self.preferences.clicks(scale_factor),
                },
            )
        }) {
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
        let scale_factor = self
            .windows
            .get(&key)
            .map_or(1.0, |window| window.scale_factor);
        let adjusted_delta = logical_wheel_delta(delta, scale_factor);

        if content_dispatch::dispatch_window_event(
            &mut self.app,
            key,
            Event::MouseWheel {
                delta: &adjusted_delta,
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
        let scale_factor = self
            .popups
            .iter()
            .find(|popup| popup.id() == popup_window_id)
            .map_or(1.0, |popup| popup.window_state.scale_factor);
        let position = logical_position(position, scale_factor);

        if let Some(popup) = self
            .popups
            .iter_mut()
            .find(|popup| popup.id() == popup_window_id)
        {
            popup.window_state.current_cursor_position = Some(position);
        }

        let update = self
            .popups
            .iter_mut()
            .find(|popup| popup.id() == popup_window_id)
            .map(|popup| {
                popup.popup.event(Event::CursorMoved {
                    position,
                    window: &popup.window_state.window,
                })
            })
            .unwrap_or_else(PopupUpdate::none);
        self.apply_popup_update(popup_window_id, update);
        self.sync_popup_cursor_icon(popup_window_id);
    }

    pub(crate) fn popup_pointer_left(&mut self, popup_window_id: WindowId) {
        let update = self
            .popups
            .iter_mut()
            .find(|popup| popup.id() == popup_window_id)
            .map(|popup| {
                popup.window_state.current_cursor_position = None;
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
        let scale_factor = self
            .popups
            .iter()
            .find(|popup| popup.id() == popup_window_id)
            .map_or(1.0, |popup| popup.window_state.scale_factor);
        let position = logical_position(position, scale_factor);

        let button = if let Some(popup) = self
            .popups
            .iter_mut()
            .find(|popup| popup.id() == popup_window_id)
        {
            // Wayland interactive operations such as server-side moves can emit
            // `PointerLeft` before the next button press even though that button press
            // still carries fresh surface-local coordinates. Refresh the cached pointer
            // position from the button event so popup interactions don't depend on a
            // prior motion event.
            popup.window_state.current_cursor_position = Some(position);
            popup.window_state.mouse_button(state, button)
        } else {
            button
        };

        let update = self
            .popups
            .iter_mut()
            .find(|popup| popup.id() == popup_window_id)
            .map(|popup| {
                popup.popup.event(Event::MouseInput {
                    state,
                    button,
                    position: Some(position),
                    window: &popup.window_state.window,
                    click_settings: self.preferences.clicks(scale_factor),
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
        let scale_factor = self
            .popups
            .iter()
            .find(|popup| popup.id() == popup_window_id)
            .map_or(1.0, |popup| popup.window_state.scale_factor);
        let adjusted_delta = logical_wheel_delta(delta, scale_factor);

        let update = self
            .popups
            .iter_mut()
            .find(|popup| popup.id() == popup_window_id)
            .map(|popup| {
                popup
                    .popup
                    .handle_mouse_wheel(&adjusted_delta, phase, source)
            })
            .unwrap_or_else(PopupUpdate::none);
        self.apply_popup_update(popup_window_id, update);
        self.sync_popup_cursor_icon(popup_window_id);
    }
}

fn logical_position(position: PhysicalPosition<f64>, scale_factor: f64) -> Point {
    Point::new(
        position.x as f32 / scale_factor as f32,
        position.y as f32 / scale_factor as f32,
    )
}

fn logical_wheel_delta(delta: MouseScrollDelta, scale_factor: f64) -> MouseScrollDelta {
    match delta {
        MouseScrollDelta::PixelDelta(delta) => MouseScrollDelta::PixelDelta(PhysicalPosition::new(
            delta.x / scale_factor,
            delta.y / scale_factor,
        )),
        // Only pixel deltas carry physical coordinates; preserve other units.
        other => other,
    }
}
