//! Popup command execution, hierarchy/focus handling and popup input forwarding.
//!
//! Content reports updates; this module applies them to runner-owned native windows
//! at existing drain boundaries. Pointer positions are converted to logical units
//! before content receives them. Preserve source-identity closure and deferred blur
//! resolution; native rendering and frame admission belong to the frame/state code.

use crate::{
    PopupResult, PopupValue,
    application::{
        Application, GuiResult, PopupState, PopupUpdate, Runner, WindowState, content_dispatch,
        runner::{popup_delivery, popup_input, popup_lifecycle::ClosingPopup},
        window_lifetime::WindowLifetime,
        window_state::sanitize_ime_cursor_area,
    },
    diagnostics,
    popup_runtime::{PopupClose, PopupCommand},
};
use skia_safe::Point;
use std::{rc::Rc, time::Instant};
use winit::{
    dpi::PhysicalPosition,
    event::{ButtonSource, Ime, KeyEvent, MouseScrollDelta, WindowEvent},
    event_loop::ActiveEventLoop,
    keyboard::ModifiersState,
    raw_window_handle::HasWindowHandle,
    window::{ImeHint, Window, WindowId},
};

// The close protocol owns collection/traversal order; native IDs, content-specific
// child notification and hiding stay on the UI-thread PopupState.
impl ClosingPopup for PopupState {
    type Id = WindowId;

    fn id(&self) -> Self::Id {
        PopupState::id(self)
    }

    fn owner_id(&self) -> Self::Id {
        self.popup.owner_window_id()
    }

    fn child_closed(&mut self, child: &Self) {
        self.popup.child_closed(&child.popup);
    }

    fn before_close(&self) {
        self.popup.before_close(self.window_state.window.as_ref());
    }
}

impl<A: Application> Runner<A> {
    pub(crate) fn sync_popup(&mut self, event_loop: &dyn ActiveEventLoop) -> GuiResult<()> {
        for command in self.popup_commands.drain() {
            match command {
                PopupCommand::Open { popup } => {
                    let mut popup = popup.into_popup(&self.fonts, &self.appearance);
                    self.close_popup_if_owner(popup.owner_window_id());
                    // A queued open can outlive its owner. Never attach cached raw
                    // ownership to a missing parent or construct an orphan popup.
                    let Some(parent) = self.parent_window_for_id(popup.owner_window_id()) else {
                        continue;
                    };

                    let parent_window_handle = match parent.window().window_handle() {
                        Ok(handle) => Some(handle.as_raw()),
                        Err(error) => {
                            diagnostics::report(format_args!(
                                "Cannot open popup for {:?}: parent handle unavailable: {error}",
                                popup.owner_window_id()
                            ));
                            continue;
                        }
                    };

                    let window: Rc<dyn Window> = event_loop
                        .create_window(
                            self.context
                                .window_attributes(popup.definition(parent_window_handle)),
                        )?
                        .into();
                    // Acquire before presentation can fail. On error/unwind this
                    // guard releases the new window before its retained ancestry.
                    let lifetime = WindowLifetime::new(window.clone(), Some(parent));
                    popup.on_window_opened(window.as_ref());
                    let mut window_state = WindowState::for_popup(&self.context, window)?;
                    window_state.sync_cursor_icon(popup.cursor_icon());
                    let hint = popup
                        .ime_cursor_area()
                        .map_or(ImeHint::NONE, |area| area.hint);
                    window_state.sync_ime_allowed(popup.ime_allowed(), hint);
                    // Native styles and presentation resources are now ready.
                    // Show immediately; the first frame follows the same redraw
                    // and frame-admission path as every subsequent frame.
                    let popup = self.popups.insert(PopupState {
                        popup,
                        window_state,
                        lifetime,
                    });
                    popup.popup.show(popup.window_state.window.as_ref());
                    popup.window_state.request_redraw();
                }
                PopupCommand::Close { source_id } => {
                    self.popups
                        .close_matching(|popup| popup.popup.source_matches(&source_id));
                }
            }
        }

        Ok(())
    }

    fn parent_window_for_id(&self, window_id: WindowId) -> Option<WindowLifetime<dyn Window>> {
        self.windows
            .values()
            .find(|window| window.id() == window_id)
            .map(|window| WindowLifetime::new(window.window.clone(), None))
            .or_else(|| {
                self.popups
                    .iter()
                    .find(|popup| popup.id() == window_id)
                    .map(|popup| popup.lifetime.clone())
            })
    }

    fn remove_popup_subtree(&mut self, window_id: WindowId) {
        self.popups.close(window_id, PopupClose::Subtree);
    }

    pub(crate) fn close_popup_if_owner(&mut self, owner_window_id: WindowId) {
        self.popups.close_owned(owner_window_id);
    }

    pub(crate) fn process_pending_popup_focus_updates(&mut self) {
        let pending = self.popups.take_pending_focus();

        pending.resolve(
            self,
            Self::popup_hierarchy_has_interaction,
            Self::apply_popup_update,
        );
    }

    // Queue the replacement before sampling the immediate wake deadline. Both
    // owner blur and popup blur must reach the same deferred-resolution boundary.
    pub(crate) fn defer_popup_focus_update(
        &mut self,
        popup_window_id: WindowId,
        update: PopupUpdate,
    ) {
        self.popups.defer_focus(popup_window_id, update);
        self.frame_clock.defer_update(Instant::now());
    }

    pub(crate) fn sync_popup_ime_allowed(&mut self, window_id: WindowId) {
        let Some(popup) = self.popups.iter_mut().find(|popup| popup.id() == window_id) else {
            return;
        };

        let ime_allowed = popup.popup.ime_allowed();
        let hint = popup
            .popup
            .ime_cursor_area()
            .map_or(ImeHint::NONE, |area| area.hint);
        popup.window_state.sync_ime_allowed(ime_allowed, hint);
    }

    pub(crate) fn sync_popup_ime_cursor_area(&mut self, window_id: WindowId) {
        let Some(popup) = self.popups.iter_mut().find(|popup| popup.id() == window_id) else {
            return;
        };

        let area = popup
            .popup
            .ime_cursor_area()
            .and_then(sanitize_ime_cursor_area);
        popup.window_state.sync_ime_cursor_area(area);
    }

    pub(crate) fn sync_popup_cursor_icon(&mut self, window_id: WindowId) {
        let Some(popup) = self.popups.iter_mut().find(|popup| popup.id() == window_id) else {
            return;
        };
        popup
            .window_state
            .sync_cursor_icon(popup.popup.cursor_icon());
    }

    fn topmost_focusable_popup_descendant(&self, owner_window_id: WindowId) -> Option<WindowId> {
        self.popups
            .input_target(owner_window_id, |popup| popup.popup.wants_focus())
    }

    pub(crate) fn forward_modifiers_to_popup(
        &mut self,
        owner_window_id: WindowId,
        modifiers: ModifiersState,
    ) -> bool {
        let target = self.topmost_focusable_popup_descendant(owner_window_id);
        popup_input::forward(
            self,
            target,
            move |this, popup_window_id| {
                this.popups
                    .iter_mut()
                    .find(|popup| popup.id() == popup_window_id)
                    .map(|popup| popup.popup.handle_modifiers_changed(modifiers))
                    .unwrap_or_else(PopupUpdate::none)
            },
            Self::apply_popup_update,
        )
    }

    pub(crate) fn forward_keyboard_input_to_popup(
        &mut self,
        owner_window_id: WindowId,
        event: &KeyEvent,
    ) -> bool {
        let target = self.topmost_focusable_popup_descendant(owner_window_id);
        popup_input::forward(
            self,
            target,
            |this, popup_window_id| {
                this.popups
                    .iter_mut()
                    .find(|popup| popup.id() == popup_window_id)
                    .map(|popup| popup.popup.handle_keyboard_input(event))
                    .unwrap_or_else(PopupUpdate::none)
            },
            Self::finish_popup_input_update,
        )
    }

    pub(crate) fn forward_ime_to_popup(&mut self, owner_window_id: WindowId, event: Ime) -> bool {
        let target = self.topmost_focusable_popup_descendant(owner_window_id);
        popup_input::forward(
            self,
            target,
            move |this, popup_window_id| {
                this.popups
                    .iter_mut()
                    .find(|popup| popup.id() == popup_window_id)
                    .map(|popup| popup.popup.handle_ime(event))
                    .unwrap_or_else(PopupUpdate::none)
            },
            Self::finish_popup_input_update,
        )
    }

    fn finish_popup_input_update(&mut self, popup_window_id: WindowId, update: PopupUpdate) {
        popup_input::finish_input_update(
            self,
            popup_window_id,
            update,
            Self::apply_popup_update,
            Self::reset_popup_caret_if_present,
            Self::sync_popup_ime_allowed,
            Self::sync_popup_cursor_icon,
        );
    }

    fn reset_popup_caret_if_present(&mut self, popup_window_id: WindowId) {
        // Input may have closed this popup while applying its update. Re-query
        // after that effect instead of retaining a mutable entry across callbacks.
        if let Some(popup) = self
            .popups
            .iter_mut()
            .find(|popup| popup.id() == popup_window_id)
        {
            popup.window_state.reset_caret_blink();
        }
    }

    pub(crate) fn apply_popup_update(&mut self, popup_window_id: WindowId, update: PopupUpdate) {
        let owner_window_id = self.top_level_owner_window_id(popup_window_id);
        // Capture only committed values before closure. Menu descendants share
        // the root opener, while a text menu belongs to its immediate picker.
        // These short borrows end before close hooks or application commands can
        // remove windows. Cloning an identity costs no allocation and occurs only
        // for a result, never for hover or ordinary redraw updates.
        let result_target = update.result.and_then(|value| {
            let target_id = if matches!(value, PopupValue::Menu(_)) {
                self.popups
                    .root(popup_window_id, |id| {
                        self.windows.key_for_native(id).is_some()
                    })?
                    .popup_id
            } else {
                popup_window_id
            };

            let popup = self.popups.iter().find(|popup| popup.id() == target_id)?;
            Some((
                popup.popup.owner_window_id(),
                PopupResult::new(popup.popup.source_id().clone(), value),
            ))
        });
        let owner_window_needs_redraw = popup_delivery::close_then_deliver(
            self,
            result_target,
            |this| this.popups.close(popup_window_id, update.close),
            |this, (owner, result)| this.deliver_popup_result(owner, &result),
        );

        if update.redraw_popup {
            self.request_popup_redraw(popup_window_id);
        }

        if (update.redraw_owner || owner_window_needs_redraw)
            && let Some(owner_window_id) = owner_window_id
        {
            self.request_any_window_redraw_by_id(owner_window_id);
        }
    }

    fn deliver_popup_result(&mut self, owner: WindowId, result: &crate::PopupResult) -> bool {
        if let Some(key) = self.windows.key_for_native(owner) {
            content_dispatch::dispatch_popup_result(&mut self.app, key, result)
        } else if let Some(popup) = self.popups.iter_mut().find(|popup| popup.id() == owner) {
            let next = popup.popup.handle_result(result);
            self.apply_popup_update(owner, next);
            false
        } else {
            false
        }
    }

    pub(crate) fn handle_popup_event(
        &mut self,
        event_loop: &dyn ActiveEventLoop,
        popup_window_id: WindowId,
        event: WindowEvent,
    ) -> GuiResult<()> {
        let child_popup_ids = self
            .popups
            .iter()
            .filter(|popup| popup.popup.owner_window_id() == popup_window_id)
            .map(PopupState::id)
            .collect::<Vec<_>>();

        for child_popup_id in child_popup_ids {
            let update = self
                .popups
                .iter_mut()
                .find(|popup| popup.id() == child_popup_id)
                .map(|popup| popup.popup.handle_owner_event(&event))
                .unwrap_or_else(PopupUpdate::none);
            self.apply_popup_update(child_popup_id, update);
        }

        match event {
            WindowEvent::CloseRequested => {
                self.remove_popup_subtree(popup_window_id);
            }
            WindowEvent::Focused(focused) => {
                if focused {
                    // Once focus comes back to this popup, any previously queued close
                    // for it is stale. This matters when moving between menus inside the
                    // same hierarchy where transient blur/focus ordering is noisy.
                    self.popups.refocused(popup_window_id);
                }

                let update = self
                    .popups
                    .iter_mut()
                    .find(|popup| popup.id() == popup_window_id)
                    .map(|popup| popup.popup.handle_focused(focused))
                    .unwrap_or_else(PopupUpdate::none);

                if !focused && update.should_close() {
                    self.defer_popup_focus_update(popup_window_id, update);
                } else {
                    self.apply_popup_update(popup_window_id, update);
                }

                self.sync_popup_ime_allowed(popup_window_id);
                self.sync_popup_cursor_icon(popup_window_id);
            }
            WindowEvent::ModifiersChanged(modifiers) => {
                let update = self
                    .popups
                    .iter_mut()
                    .find(|popup| popup.id() == popup_window_id)
                    .map(|popup| popup.popup.handle_modifiers_changed(modifiers.state()))
                    .unwrap_or_else(PopupUpdate::none);
                self.apply_popup_update(popup_window_id, update);
            }
            WindowEvent::PointerMoved { position, .. } => {
                let scale_factor = self
                    .popups
                    .iter()
                    .find(|popup| popup.id() == popup_window_id)
                    .map_or(1.0, |popup| popup.window_state.scale_factor);
                let position = Point::new(
                    position.x as f32 / scale_factor as f32,
                    position.y as f32 / scale_factor as f32,
                );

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
                    .map(|popup| popup.popup.handle_cursor_moved(position))
                    .unwrap_or_else(PopupUpdate::none);
                self.apply_popup_update(popup_window_id, update);
                self.sync_popup_cursor_icon(popup_window_id);
            }
            WindowEvent::PointerLeft { .. } => {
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

            WindowEvent::PointerButton {
                state,
                button,
                position,
                ..
            } => {
                let ButtonSource::Mouse(button) = button else {
                    self.sync_windows(event_loop)?;
                    return Ok(());
                };

                let scale_factor = self
                    .popups
                    .iter()
                    .find(|popup| popup.id() == popup_window_id)
                    .map_or(1.0, |popup| popup.window_state.scale_factor);
                let position = Point::new(
                    position.x as f32 / scale_factor as f32,
                    position.y as f32 / scale_factor as f32,
                );

                if let Some(popup) = self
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
                }

                let update = self
                    .popups
                    .iter_mut()
                    .find(|popup| popup.id() == popup_window_id)
                    .map(|popup| popup.popup.handle_mouse_input(state, button))
                    .unwrap_or_else(PopupUpdate::none);
                self.finish_popup_input_update(popup_window_id, update);
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let scale_factor = self
                    .popups
                    .iter()
                    .find(|popup| popup.id() == popup_window_id)
                    .map_or(1.0, |popup| popup.window_state.scale_factor);
                let adjusted_delta = match delta {
                    MouseScrollDelta::PixelDelta(delta) => MouseScrollDelta::PixelDelta(
                        PhysicalPosition::new(delta.x / scale_factor, delta.y / scale_factor),
                    ),
                    // Only pixel deltas carry physical coordinates; preserve other units.
                    other => other,
                };

                let update = self
                    .popups
                    .iter_mut()
                    .find(|popup| popup.id() == popup_window_id)
                    .map(|popup| popup.popup.handle_mouse_wheel(&adjusted_delta))
                    .unwrap_or_else(PopupUpdate::none);
                self.apply_popup_update(popup_window_id, update);
                self.sync_popup_cursor_icon(popup_window_id);
            }
            WindowEvent::KeyboardInput { event, .. } => {
                let update = self
                    .popups
                    .iter_mut()
                    .find(|popup| popup.id() == popup_window_id)
                    .map(|popup| popup.popup.handle_keyboard_input(&event))
                    .unwrap_or_else(PopupUpdate::none);
                self.finish_popup_input_update(popup_window_id, update);
            }
            WindowEvent::Ime(event) => {
                let update = self
                    .popups
                    .iter_mut()
                    .find(|popup| popup.id() == popup_window_id)
                    .map(|popup| popup.popup.handle_ime(event))
                    .unwrap_or_else(PopupUpdate::none);
                self.finish_popup_input_update(popup_window_id, update);
            }
            WindowEvent::SurfaceResized(size) => {
                if let Some(popup) = self
                    .popups
                    .iter_mut()
                    .find(|popup| popup.id() == popup_window_id)
                {
                    popup
                        .window_state
                        .resize_render_targets(size.width, size.height)?;
                }

                self.request_popup_redraw(popup_window_id);
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                if let Some(popup) = self
                    .popups
                    .iter_mut()
                    .find(|popup| popup.id() == popup_window_id)
                {
                    popup.window_state.scale_factor = scale_factor;
                }

                self.sync_popup_ime_cursor_area(popup_window_id);
                self.request_popup_redraw(popup_window_id);
            }
            WindowEvent::Occluded(occluded) => {
                if let Some(popup) = self
                    .popups
                    .iter_mut()
                    .find(|popup| popup.id() == popup_window_id)
                {
                    popup.window_state.occluded = occluded;

                    if !occluded {
                        popup.window_state.request_redraw();
                    }
                }
            }
            WindowEvent::RedrawRequested => {
                self.render_popup(popup_window_id)?;
            }
            _ => {}
        }

        self.sync_windows(event_loop)?;
        self.apply_global_redraw_requests();
        Ok(())
    }

    fn popup_hierarchy_has_interaction(&self, popup_window_id: WindowId) -> bool {
        self.popups.has_interaction(
            popup_window_id,
            |id| self.windows.contains_native(id),
            |owner_window_id| {
                self.windows
                    .key_for_native(owner_window_id)
                    .and_then(|key| self.windows.get(&key))
                    .is_some_and(|window| window.window.has_focus())
            },
            |popup| popup.window_state.window.has_focus(),
            |popup| popup.window_state.current_cursor_position.is_some(),
        )
    }

    fn top_level_owner_window_id(&self, popup_window_id: WindowId) -> Option<WindowId> {
        self.popups
            .root(popup_window_id, |id| self.windows.contains_native(id))
            .map(|root| root.owner_id)
    }
}
