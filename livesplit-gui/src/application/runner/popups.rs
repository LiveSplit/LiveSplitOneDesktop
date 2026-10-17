//! Popup command execution, hierarchy/focus handling and popup input forwarding.
//!
//! Content reports updates; this module applies them to runner-owned native windows
//! at existing drain boundaries. Pointer positions are converted to logical units
//! before content receives them. Preserve source-identity closure and deferred blur
//! resolution; native rendering and frame admission belong to the frame/state code.

use skia_safe::Point;
use std::{rc::Rc, time::Instant};
use winit::{
    event::{ButtonSource, Ime, KeyEvent, MouseScrollDelta, WindowEvent},
    event_loop::ActiveEventLoop,
    keyboard::ModifiersState,
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
    window::{ImeHint, Window, WindowId},
};

use super::super::{
    Application, GuiResult, PopupState, PopupUpdate, Runner, WindowState,
    window_state::sanitize_ime_cursor_area,
};
use crate::popup_runtime::{PopupCommand, drain_popup_commands};

impl<A: Application> Runner<A> {
    pub(in crate::application) fn sync_popup(
        &mut self,
        event_loop: &dyn ActiveEventLoop,
    ) -> GuiResult<()> {
        for command in drain_popup_commands() {
            match command {
                PopupCommand::Open { popup } => {
                    let mut popup = *popup;
                    self.close_popup_if_owner(popup.owner_window_id());
                    let parent_window_handle =
                        self.raw_window_handle_for_window_id(popup.owner_window_id());
                    let window: Rc<dyn Window> = event_loop
                        .create_window(
                            self.context
                                .window_attributes(popup.definition(parent_window_handle)),
                        )?
                        .into();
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
                    self.popups.push(PopupState {
                        popup,
                        window_state,
                    });
                    let popup = self.popups.last().unwrap();
                    popup.popup.show(popup.window_state.window.as_ref());
                    popup.window_state.request_redraw();
                }
                PopupCommand::Close { source_id } => {
                    if let Some(window_id) = self
                        .popups
                        .iter()
                        .find(|popup| popup.popup.source_matches(&source_id))
                        .map(PopupState::id)
                    {
                        self.remove_popup_subtree(window_id);
                    }
                }
            }
        }

        Ok(())
    }

    fn raw_window_handle_for_window_id(&self, window_id: WindowId) -> Option<RawWindowHandle> {
        self.windows
            .values()
            .find(|window| window.id() == window_id)
            .map(|window| window.window.as_ref())
            .or_else(|| {
                self.popups
                    .iter()
                    .find(|popup| popup.id() == window_id)
                    .map(|popup| popup.window_state.window.as_ref())
            })
            .and_then(|window| window.window_handle().ok().map(|handle| handle.as_raw()))
    }

    fn remove_popup_by_id(&mut self, window_id: WindowId) {
        self.pending_popup_focus_updates
            .retain(|(pending_id, _)| *pending_id != window_id);
        if let Some(index) = self.popups.iter().position(|popup| popup.id() == window_id) {
            let popup = self.popups.remove(index);
            if let Some(parent) = self
                .popups
                .iter_mut()
                .find(|parent| parent.id() == popup.popup.owner_window_id())
            {
                parent.popup.child_closed(&popup.popup);
            }
            popup.popup.before_close();
        }
    }

    fn remove_popup_subtree(&mut self, window_id: WindowId) {
        while let Some(child_id) = self
            .popups
            .iter()
            .find(|popup| popup.popup.owner_window_id() == window_id)
            .map(PopupState::id)
        {
            self.remove_popup_subtree(child_id);
        }

        self.remove_popup_by_id(window_id);
    }

    pub(super) fn close_popup_if_owner(&mut self, owner_window_id: WindowId) {
        while let Some(window_id) = self
            .popups
            .iter()
            .find(|popup| popup.popup.owner_window_id() == owner_window_id)
            .map(PopupState::id)
        {
            self.remove_popup_subtree(window_id);
        }
    }

    pub(super) fn process_pending_popup_focus_updates(&mut self) {
        let pending = std::mem::take(&mut self.pending_popup_focus_updates);

        for (popup_window_id, update) in pending {
            if self.popup_hierarchy_has_interaction(popup_window_id) {
                continue;
            }

            self.apply_popup_update(popup_window_id, update);
        }
    }

    pub(super) fn sync_popup_ime_allowed(&mut self, window_id: WindowId) {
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

    pub(super) fn sync_popup_ime_cursor_area(&mut self, window_id: WindowId) {
        let Some(popup) = self.popups.iter_mut().find(|popup| popup.id() == window_id) else {
            return;
        };
        let area = popup
            .popup
            .ime_cursor_area()
            .and_then(sanitize_ime_cursor_area);
        popup.window_state.sync_ime_cursor_area(area);
    }

    pub(super) fn sync_popup_cursor_icon(&mut self, window_id: WindowId) {
        let Some(popup) = self.popups.iter_mut().find(|popup| popup.id() == window_id) else {
            return;
        };
        popup
            .window_state
            .sync_cursor_icon(popup.popup.cursor_icon());
    }

    fn topmost_focusable_popup_descendant(&self, owner_window_id: WindowId) -> Option<WindowId> {
        let mut current_owner = owner_window_id;
        let mut target = None;

        loop {
            let next = self
                .popups
                .iter()
                .rev()
                .find(|popup| {
                    popup.popup.owner_window_id() == current_owner && popup.popup.wants_focus()
                })
                .map(PopupState::id);

            let Some(next) = next else {
                return target;
            };

            target = Some(next);
            current_owner = next;
        }
    }

    pub(super) fn forward_modifiers_to_popup(
        &mut self,
        owner_window_id: WindowId,
        modifiers: ModifiersState,
    ) -> bool {
        let Some(popup_window_id) = self.topmost_focusable_popup_descendant(owner_window_id) else {
            return false;
        };

        let update = self
            .popups
            .iter_mut()
            .find(|popup| popup.id() == popup_window_id)
            .map(|popup| popup.popup.handle_modifiers_changed(modifiers))
            .unwrap_or_else(PopupUpdate::none);
        self.apply_popup_update(popup_window_id, update);
        true
    }

    pub(super) fn forward_keyboard_input_to_popup(
        &mut self,
        owner_window_id: WindowId,
        event: &KeyEvent,
    ) -> bool {
        let Some(popup_window_id) = self.topmost_focusable_popup_descendant(owner_window_id) else {
            return false;
        };

        let update = self
            .popups
            .iter_mut()
            .find(|popup| popup.id() == popup_window_id)
            .map(|popup| popup.popup.handle_keyboard_input(event))
            .unwrap_or_else(PopupUpdate::none);
        self.apply_popup_update(popup_window_id, update);
        if update.redraw_popup
            && let Some(popup) = self
                .popups
                .iter_mut()
                .find(|popup| popup.id() == popup_window_id)
        {
            popup.window_state.reset_caret_blink();
        }
        self.sync_popup_ime_allowed(popup_window_id);
        self.sync_popup_cursor_icon(popup_window_id);
        true
    }

    pub(super) fn forward_ime_to_popup(&mut self, owner_window_id: WindowId, event: Ime) -> bool {
        let Some(popup_window_id) = self.topmost_focusable_popup_descendant(owner_window_id) else {
            return false;
        };

        let update = self
            .popups
            .iter_mut()
            .find(|popup| popup.id() == popup_window_id)
            .map(|popup| popup.popup.handle_ime(event))
            .unwrap_or_else(PopupUpdate::none);
        self.apply_popup_update(popup_window_id, update);
        if update.redraw_popup
            && let Some(popup) = self
                .popups
                .iter_mut()
                .find(|popup| popup.id() == popup_window_id)
        {
            popup.window_state.reset_caret_blink();
        }
        self.sync_popup_ime_allowed(popup_window_id);
        self.sync_popup_cursor_icon(popup_window_id);
        true
    }

    pub(super) fn apply_popup_update(&mut self, popup_window_id: WindowId, update: PopupUpdate) {
        let owner_window_id = self.top_level_owner_window_id(popup_window_id);
        if update.should_close {
            if update.close_ancestors {
                self.remove_popup_hierarchy(popup_window_id);
            } else {
                self.remove_popup_subtree(popup_window_id);
            }
        }
        let owner_window_needs_redraw = owner_window_id
            .and_then(|owner_window_id| self.window_ids.get(&owner_window_id).copied())
            .is_some_and(|owner_key| {
                // Popup-backed controls mutate shared handle state while the popup owns
                // input. The owner window otherwise doesn't reconcile that state until
                // another input event arrives, which delays previews such as the
                // settings dialog's language/theme updates. Trigger the owner-side
                // reconciliation as soon as the popup commit closes.
                self.app.on_window_popup_state_changed(owner_key)
            });
        if update.redraw_popup {
            self.request_popup_redraw(popup_window_id);
        }
        if (update.redraw_owner || owner_window_needs_redraw)
            && let Some(owner_window_id) = owner_window_id
        {
            self.request_any_window_redraw_by_id(owner_window_id);
        }
    }

    pub(in crate::application) fn handle_popup_event(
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
                    self.pending_popup_focus_updates
                        .retain(|(pending_id, _)| *pending_id != popup_window_id);
                }

                let update = self
                    .popups
                    .iter_mut()
                    .find(|popup| popup.id() == popup_window_id)
                    .map(|popup| popup.popup.handle_focused(focused))
                    .unwrap_or_else(PopupUpdate::none);
                if !focused && update.should_close {
                    self.pending_popup_focus_updates
                        .retain(|(pending_id, _)| *pending_id != popup_window_id);
                    self.pending_popup_focus_updates
                        .push((popup_window_id, update));
                    self.frame_wake_scheduler.schedule(Some(Instant::now()));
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
                if let Some(popup) = self
                    .popups
                    .iter_mut()
                    .find(|popup| popup.id() == popup_window_id)
                {
                    popup.window_state.current_cursor_position = None;
                }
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
                self.apply_popup_update(popup_window_id, update);
                if update.redraw_popup
                    && let Some(popup) = self
                        .popups
                        .iter_mut()
                        .find(|popup| popup.id() == popup_window_id)
                {
                    popup.window_state.reset_caret_blink();
                }
                self.sync_popup_ime_allowed(popup_window_id);
                self.sync_popup_cursor_icon(popup_window_id);
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let scale_factor = self
                    .popups
                    .iter()
                    .find(|popup| popup.id() == popup_window_id)
                    .map_or(1.0, |popup| popup.window_state.scale_factor);
                let adjusted_delta = match delta {
                    MouseScrollDelta::PixelDelta(delta) => {
                        MouseScrollDelta::PixelDelta(winit::dpi::PhysicalPosition::new(
                            delta.x / scale_factor,
                            delta.y / scale_factor,
                        ))
                    }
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
                self.apply_popup_update(popup_window_id, update);
                if update.redraw_popup
                    && let Some(popup) = self
                        .popups
                        .iter_mut()
                        .find(|popup| popup.id() == popup_window_id)
                {
                    popup.window_state.reset_caret_blink();
                }
                self.sync_popup_ime_allowed(popup_window_id);
                self.sync_popup_cursor_icon(popup_window_id);
            }
            WindowEvent::Ime(event) => {
                let update = self
                    .popups
                    .iter_mut()
                    .find(|popup| popup.id() == popup_window_id)
                    .map(|popup| popup.popup.handle_ime(event))
                    .unwrap_or_else(PopupUpdate::none);
                self.apply_popup_update(popup_window_id, update);
                if update.redraw_popup
                    && let Some(popup) = self
                        .popups
                        .iter_mut()
                        .find(|popup| popup.id() == popup_window_id)
                {
                    popup.window_state.reset_caret_blink();
                }
                self.sync_popup_ime_allowed(popup_window_id);
                self.sync_popup_cursor_icon(popup_window_id);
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
        let Some(root_id) = self.popup_hierarchy_root_id(popup_window_id) else {
            return false;
        };
        let owner_window_focused = self
            .top_level_owner_window_id(popup_window_id)
            .and_then(|owner_window_id| self.window_ids.get(&owner_window_id).copied())
            .and_then(|key| self.windows.get(&key))
            .is_some_and(|window| window.window.has_focus());

        self.popups.iter().any(|popup| {
            self.popup_hierarchy_root_id(popup.id()) == Some(root_id)
                // Consult the actual native focus state here rather than relying on the
                // ordering of popup focus events. That keeps OS-level app switches and
                // internal popup hierarchy focus transfers distinct.
                && (popup.window_state.window.has_focus()
                    || (owner_window_focused
                        && popup.window_state.current_cursor_position.is_some()))
        })
    }

    fn popup_hierarchy_root_id(&self, popup_window_id: WindowId) -> Option<WindowId> {
        let mut current_popup_id = popup_window_id;

        loop {
            let owner_window_id = self
                .popups
                .iter()
                .find(|popup| popup.id() == current_popup_id)
                .map(|popup| popup.popup.owner_window_id())?;

            if self.window_ids.contains_key(&owner_window_id) {
                return Some(current_popup_id);
            }

            current_popup_id = owner_window_id;
        }
    }

    fn top_level_owner_window_id(&self, popup_window_id: WindowId) -> Option<WindowId> {
        let mut current_popup_id = popup_window_id;

        loop {
            let owner_window_id = self
                .popups
                .iter()
                .find(|popup| popup.id() == current_popup_id)
                .map(|popup| popup.popup.owner_window_id())?;

            if self.window_ids.contains_key(&owner_window_id) {
                return Some(owner_window_id);
            }

            current_popup_id = owner_window_id;
        }
    }

    fn remove_popup_hierarchy(&mut self, popup_window_id: WindowId) {
        let mut current_popup_id = Some(popup_window_id);

        while let Some(window_id) = current_popup_id {
            let owner_window_id = self
                .popups
                .iter()
                .find(|popup| popup.id() == window_id)
                .map(|popup| popup.popup.owner_window_id());
            self.remove_popup_subtree(window_id);
            current_popup_id = owner_window_id
                .filter(|owner| self.popups.iter().any(|popup| popup.id() == *owner));
        }
    }
}
