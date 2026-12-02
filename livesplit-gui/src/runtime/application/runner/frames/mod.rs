//! Runner redraw requests and admitted window/popup rendering.
//!
//! Per-window state/presenters admit frames; application animation is sampled after
//! admission. Scheduling lives separately from rendering. This module owns no native
//! windows and retains application synchronization and redraw coalescing order.

pub(crate) mod scheduling;

use crate::{
    WindowId, WindowKey,
    host::scroll,
    host::switch::{NativeSwitch, Slot},
    platform::{window::popup::apply_popup_window_theme, windowing::NativeWindowOps},
    popup::PopupPaintInputs,
    runtime::application::{
        Application, GuiResult, PopupState, Runner, WindowState, content_dispatch,
        frame_clock::FrameClock,
    },
    widgets::{Event, RenderState},
};
use dpi::LogicalSize;
use std::{rc::Rc, time::Instant};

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
        // A native switch click or text edit may be what requested this
        // redraw. Its control must apply it before the frame paints the old
        // value.
        self.deliver_native_input();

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
                    window: &window.window,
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

        if crate::platform::controls::text_editor::SUPPORTED
            && let Some(window) = self.windows.get_mut(&key)
        {
            // Publish only after the corresponding drawn frame succeeded; native
            // views never read the tree during a renderer callback.
            content_dispatch::present_native_text(&mut self.app, key, &window.native_text_frame);
            window.present_native_text();
        }

        if crate::platform::controls::switch::SUPPORTED
            && let Some(window) = self.windows.get_mut(&key)
        {
            // Publish only after the corresponding drawn frame succeeded, so a
            // native switch and its retained label never disagree on layout.
            // The pass walks the tree once per painted frame; idle windows
            // paint no frames and so pay nothing.
            content_dispatch::present_native_switches(
                &mut self.app,
                key,
                &window.native_switch_frame,
            );
            window.present_native_switches();
        }

        self.refresh_window_label(key);
        self.sync_ime_allowed_for(key);
        if let Some(service) = self
            .windows
            .get(&key)
            .and_then(|w| w.window.native().retained_text_service())
        {
            service.layout_changed();
        }
        self.sync_ime_cursor_area_for(key);
        self.sync_cursor_icon_for(key);
        self.sync_accessibility_for(key);
        Ok(())
    }

    /// Deliver every native switch click and committed text edit recorded
    /// since the last delivery, as input through ordinary content dispatch, so
    /// applications synchronize control-bound state as after a pointer click
    /// or typing.
    ///
    /// AppKit handles clicks on switches and typing in text views in its own
    /// event handling, outside winit; the native controls only record what
    /// happened and request a redraw or wake the runner. Winit runs requested
    /// redraws late, after queued input, so waiting for the redraw would let a
    /// later tab change or OK act on the old value. The runner therefore
    /// drains native input before handling any window event, preference
    /// refresh or accessibility action, and again before painting. Without
    /// pending input this is one allocation-free scan of each window's hosts.
    pub(crate) fn deliver_native_input(&mut self) {
        self.deliver_native_text();
        self.deliver_native_switch_activations();
    }

    fn deliver_native_text(&mut self) {
        if !crate::platform::controls::text_editor::SUPPORTED && !WindowState::RETAINED_TEXT_STORE {
            return;
        }

        if self.windows.values().any(WindowState::pending_native_edit) {
            // Only after an edit: dispatch may change the window set.
            let keys = self.windows.keys().copied().collect::<Vec<_>>();
            for key in keys {
                self.drain_native_text(key);
            }
        }

        if self
            .popups
            .iter()
            .any(|popup| popup.window_state.pending_native_edit())
        {
            let popups = self.popups.iter().map(PopupState::id).collect::<Vec<_>>();
            for popup in popups {
                self.drain_popup_native_text(popup);
            }
        }
    }

    fn deliver_native_switch_activations(&mut self) {
        if !crate::platform::controls::switch::SUPPORTED {
            return;
        }

        // Snapshot only hosts with clicks. Empty idle scans allocate nothing.
        let keys = self
            .windows
            .iter()
            .filter(|(_, window)| window.switch_host.next_pending_activation().is_some())
            .map(|(&key, _)| key)
            .collect::<Vec<_>>();
        for key in keys {
            let windows = &self.windows;
            let app = &mut self.app;
            deliver_activations(
                || {
                    windows
                        .get(&key)
                        .and_then(|window| window.switch_host.next_pending_activation())
                },
                |event| {
                    content_dispatch::dispatch_window_event(app, key, event);
                },
            );
        }

        // Dispatch can close the panel. Take its activation separately from
        // applying the update and look the host up again for the next click.
        let ids = self
            .popups
            .iter()
            .filter(|popup| {
                popup
                    .window_state
                    .switch_host
                    .next_pending_activation()
                    .is_some()
            })
            .map(PopupState::id)
            .collect::<Vec<_>>();
        for id in ids {
            while let Some(popup) = self.popups.iter_mut().find(|entry| entry.id() == id) {
                let Some(slot) = popup.window_state.switch_host.next_pending_activation() else {
                    break;
                };
                let update =
                    popup
                        .popup
                        .event(Event::NativeSwitchActivated(crate::NativeSwitch::for_slot(
                            &slot,
                        )));
                slot.take_activation();
                self.apply_popup_update(id, update);
            }
        }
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

        if let Some(size) = window
            .window
            .native()
            .request_surface_size(requested_size.into())
        {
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

        // As for windows, sample animation time only after the presenter
        // admitted the frame, so animation reaches the display with the
        // youngest possible state.
        let frame_update =
            FrameClock::animation_time(popup.popup.animating(), Instant::now).map(|now| {
                popup.popup.advance_frame(
                    now,
                    &popup.window_state.window,
                    scroll::Frame::new(&popup.window_state.scroll_host),
                )
            });

        let fonts = self.fonts.clone();
        let appearance = self.appearance.get();
        // The native material behind the rows (macOS) must match the theme
        // they are about to paint with, even if it changed while open.
        if let Some(theme) = popup.popup.window_theme_change(appearance)
            && popup.has_material
        {
            apply_popup_window_theme(popup.window_state.window.native(), theme);
        }
        // A native material needs transparent content above it. Ask the
        // current presenter because a window can switch backends after opening.
        let material = popup.has_material && popup.window_state.presenter.reveals_material();
        popup
            .window_state
            .render(|canvas, width, height, caret_visible| {
                popup
                    .popup
                    .render(
                        canvas.cleared(),
                        &fonts,
                        width,
                        height,
                        caret_visible,
                        PopupPaintInputs {
                            chrome: crate::platform::window::popup::POPUP_CHROME,
                            appearance,
                            material,
                            text_input_menu_labels: &self.text_input_menu_labels,
                        },
                    )
                    .map(|()| None)
            })?;

        if crate::platform::controls::text_editor::SUPPORTED {
            // Popup text fields follow the window path: publish only after
            // their drawn frame succeeded, never from a renderer callback.
            popup
                .popup
                .present_native_text(&popup.window_state.native_text_frame);
            popup.window_state.present_native_text();
        }

        if crate::platform::controls::switch::SUPPORTED && popup.popup.hosts_controls() {
            popup.popup.event(Event::PresentNativeSwitches(
                &popup.window_state.native_switch_frame,
            ));
            popup.window_state.present_native_switches();
        }

        if let Some(update) = frame_update {
            self.apply_popup_update(window_id, update);
        }

        self.refresh_popup_label(window_id);
        self.sync_popup_ime_allowed(window_id);
        if WindowState::RETAINED_TEXT_STORE
            && let Some(host) = self
                .host_for_popup(window_id)
                .and_then(|key| self.windows.get(&key))
            && let Some(service) = host.window.native().retained_text_service()
        {
            service.layout_changed();
        }
        self.sync_popup_ime_cursor_area(window_id);
        self.sync_popup_cursor_icon(window_id);
        // Glide can move rows and the active option without another input
        // event. Publish the geometry just painted, including scale changes.
        self.sync_popup_accessibility(window_id);
        Ok(())
    }
}

/// Deliver every pending native click, one event per click, oldest slot
/// first as `next` yields them.
///
/// Delivering them one at a time lets the caller run the application's whole
/// synchronization after each, so two switches changed before delivery are
/// both committed. A click its toggle did not take (the toggle dropped or left
/// the tree meanwhile) is discarded, so every slot is visited once.
pub(crate) fn deliver_activations(
    mut next: impl FnMut() -> Option<Rc<Slot>>,
    mut dispatch: impl FnMut(Event<'_>),
) {
    while let Some(slot) = next() {
        dispatch(Event::NativeSwitchActivated(NativeSwitch::for_slot(&slot)));
        slot.take_activation();
    }
}

#[cfg(test)]
mod tests {
    use super::{Event, NativeSwitch, Slot, deliver_activations};
    use std::rc::Rc;

    #[test]
    fn pending_clicks_are_delivered_one_event_each_and_never_twice() {
        let first = Rc::new(Slot::default());
        let second = Rc::new(Slot::default());
        // A toggle that left the tree: nobody takes its click.
        let orphan = Rc::new(Slot::default());
        first.activate(true);
        second.activate(false);
        orphan.activate(true);

        let slots = [first.clone(), second.clone(), orphan.clone()];
        let mut delivered = Vec::new();
        deliver_activations(
            || slots.iter().find(|slot| slot.has_activation()).cloned(),
            |event| {
                let Event::NativeSwitchActivated(switch) = event else {
                    panic!("only activations are delivered");
                };
                // Each event addresses exactly one slot, so the application
                // can synchronize after every single change.
                let owners = [&first, &second]
                    .into_iter()
                    .filter(|slot| switch.is(slot))
                    .collect::<Vec<_>>();
                assert!(owners.len() <= 1);
                if let Some(owner) = owners.first() {
                    delivered.push(owner.take_activation());
                }
            },
        );

        assert_eq!(delivered, [Some(true), Some(false)]);
        assert!(slots.iter().all(|slot| !slot.has_activation()));
        assert!(!NativeSwitch::unowned().is(&first));
    }
}
