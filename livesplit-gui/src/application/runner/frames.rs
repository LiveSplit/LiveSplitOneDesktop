//! Runner redraw requests and admitted window/popup rendering.
//!
//! Per-window state/presenters admit frames; application animation is sampled after
//! admission. Scheduling lives separately from rendering. This module owns no native
//! windows and retains application synchronization and redraw coalescing order.

use crate::{
    application::{
        Application, GuiResult, Runner, WindowKey, content_dispatch, frame_clock::FrameClock,
    },
    popup_runtime::PopupPaintInputs,
    scroll,
    widgets::{Event, RenderState},
};
use std::time::Instant;
use winit::{dpi::LogicalSize, window::WindowId};

impl<A: Application> Runner<A> {
    pub(crate) fn request_window_redraw(&self, key: WindowKey) {
        if let Some(window) = self.windows.get(&key) {
            window.request_redraw();
        }
    }

    pub(crate) fn request_popup_redraw(&self, window_id: WindowId) {
        if let Some(popup) = self.popups.iter().find(|popup| popup.id() == window_id) {
            popup.window_state.request_redraw();
        }
    }

    pub(crate) fn request_any_window_redraw_by_id(&self, window_id: WindowId) {
        if let Some(key) = self.windows.key_for_native(window_id) {
            self.request_window_redraw(key);
        } else {
            self.request_popup_redraw(window_id);
        }
    }

    pub(crate) fn request_all_window_redraws(&self) {
        for key in self.windows.keys().copied() {
            self.request_window_redraw(key);
        }

        for popup in self.popups.iter() {
            popup.window_state.request_redraw();
        }
    }

    pub(crate) fn apply_global_redraw_requests(&mut self) {
        let needs_redraw = self.app.take_global_redraw_request();

        if needs_redraw {
            self.request_all_window_redraws();
        }
    }

    pub(crate) fn render_window(&mut self, key: WindowKey) -> GuiResult<()> {
        let Some(window) = self.windows.get_mut(&key) else {
            return Ok(());
        };

        if !window.begin_redraw()? {
            return Ok(());
        }

        // Sample animation time only after DXGI has admitted the frame. A fixed
        // timer (or an update before the wait) would cap refresh rate or increase
        // the age of the input/animation state that reaches the display.
        if let Some(now) = FrameClock::animation_time(
            content_dispatch::frame_request(&self.app, key).needs_frame(),
            Instant::now,
        ) {
            content_dispatch::dispatch_window_event(
                &mut self.app,
                key,
                Event::Frame {
                    now,
                    window: window.window.as_ref(),
                    scroll: scroll::Frame::new(&window.scroll_host),
                },
            );
        }

        let selection_active = self.windows.get(&key).is_some_and(|window| {
            self.popups
                .selection_active(window.id(), self.focused_window, |id| {
                    self.windows.key_for_native(id).is_some()
                })
        });
        let app = &mut self.app;
        let fonts = self.fonts.clone();
        let Some(window) = self.windows.get_mut(&key) else {
            return Ok(());
        };

        let pointer_position = window.current_cursor_position;
        let active = self.focused_window == Some(window.id());
        let requested_size = window.render(|canvas, width, height, caret_visible| {
            content_dispatch::render(
                app,
                key,
                canvas,
                &fonts,
                width,
                height,
                RenderState {
                    selection_active,
                    caret_visible: active && caret_visible,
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

    pub(crate) fn render_popup(&mut self, window_id: WindowId) -> GuiResult<()> {
        let Some(popup) = self.popups.iter_mut().find(|popup| popup.id() == window_id) else {
            return Ok(());
        };

        if !popup.window_state.begin_redraw()? {
            return Ok(());
        }

        let fonts = self.fonts.clone();
        let appearance = self.appearance.get();
        // The native material behind the rows (macOS) must match the theme
        // they are about to paint with, even if it changed while open.
        popup
            .popup
            .sync_window_theme(popup.window_state.window.as_ref(), appearance);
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
                        PopupPaintInputs {
                            appearance,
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
