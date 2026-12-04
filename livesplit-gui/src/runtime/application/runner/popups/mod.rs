//! Popup command execution, hierarchy/focus handling and popup input forwarding.
//!
//! Content reports updates; this module applies them to runner-owned native windows
//! at existing drain boundaries. Pointer dispatch delegates logical-unit conversion
//! to the shared pointer module. Preserve source-identity closure and deferred blur
//! resolution; native rendering and frame admission belong to the frame/state code.

mod accessibility;
mod delivery;
mod focus;
mod hierarchy;
mod hosted_input;
mod input;
mod lifecycle;
mod screen_pick;

pub(crate) use hierarchy::PopupHierarchy;
pub(crate) use screen_pick::ScreenPick;

use crate::{
    PopupResult, PopupValue, WindowId, diagnostics,
    interaction::events::{ElementState, Ime, ImeHint, KeyEvent, ModifiersState},
    platform::{
        backend::{EventLoop, NativeWindow},
        desktop::application::Session as NativeApplication,
        window::popup::{
            OWNER_HOSTS_POPUP_INPUT, PopupHandle, apply_popup_window_appearance, hide_popup_window,
            popup_material_needs_transparency, popup_opening_focus, popup_owner,
            popup_window_handle, show_popup_window,
        },
        windowing::{
            EventLoopOps, NativeWindowOps, PopupSpec, SurfaceRequirements, WindowEvent,
            handles::WindowHandle,
        },
    },
    popup::{OwnerInput, PopupClose, PopupCommand, PopupWindow},
    runtime::application::{
        Application, GuiResult, PopupState, PopupUpdate, Runner, WindowState,
        accessibility_bridge::{AccessibilityTarget, AccessibilityWindowState},
        content_dispatch,
        runner::{popups::lifecycle::ClosingPopup, windows},
        windows::{lifetime::WindowLifetime, state::sanitize_ime_cursor_area},
    },
    widgets::Event,
};
use raw_window_handle::HasWindowHandle;
use std::{mem, ops::ControlFlow, sync::Arc, time::Instant};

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
        if self.popup.child_closed(&child.popup) {
            // Closing a child changes the parent's expanded accessibility
            // state even when its pixels happen to be unchanged.
            self.window_state.request_redraw();
        }
    }

    fn before_close(&self) {
        hide_popup_window(self.window_state.window.native(), self.native_handle);
    }
}

impl<A: Application> Runner<A> {
    /// A compositor can configure a popup after creation and can reposition it
    /// without changing its size. Refresh only when pointer motion actually
    /// needs submenu aim geometry, never on unchanged drawing/idle frames.
    pub(crate) fn refresh_menu_child_geometry(&mut self, parent_id: WindowId) {
        let Some(source) = self
            .popups
            .iter()
            .find(|popup| popup.id() == parent_id)
            .and_then(|popup| popup.popup.submenu_source())
            .cloned()
        else {
            return;
        };
        let Some(child) = self
            .popups
            .iter()
            .find(|popup| popup.popup.source_matches(&source))
            .map(|popup| popup.window_state.window.duplicate())
        else {
            return;
        };
        if let Some(parent) = self.popups.iter_mut().find(|popup| popup.id() == parent_id) {
            parent
                .popup
                .refresh_menu_geometry(&parent.window_state.window);
            parent.popup.child_opened(&source, &child);
        }
    }

    /// Suggestion lists explicitly release editing keys. Close and publish any
    /// accepted row before routing the original event through ordinary owner
    /// dispatch. Other popups retain their existing modal keyboard ownership.
    pub(crate) fn return_popup_key_to_owner(
        &mut self,
        source: WindowId,
        event: &KeyEvent,
    ) -> Option<WindowId> {
        let target = self.topmost_input_popup_descendant(source).or_else(|| {
            self.popups
                .iter()
                .any(|popup| popup.id() == source)
                .then_some(source)
        })?;
        let native_intent = self
            .key_interpretation(source)
            .map_or(ControlFlow::Continue(()), |input| input.preview(event));
        let popup = self.popups.iter_mut().find(|popup| popup.id() == target)?;
        let handoff = if popup.popup.retains_owner_focus() {
            match native_intent {
                ControlFlow::Continue(()) => popup.popup.return_key_to_owner(event),
                ControlFlow::Break(None) => None,
                ControlFlow::Break(Some(command)) => {
                    popup.popup.return_edit_to_owner(command, event.repeat)
                }
            }
        } else {
            popup.popup.return_key_to_owner(event)
        }?;
        let owner = popup.popup.owner_window_id();

        // AppKit may have interpreted this press before the companion key event.
        // Move that per-window command buffer with the key, preserving native
        // remappings and avoiding a second raw-key interpretation. Owner-forwarded
        // keys already have their buffer on the owner and must leave it there.
        let native_input = (source == target).then(|| {
            (
                mem::take(&mut popup.window_state.key_interpretation),
                popup.window_state.modifiers,
            )
        });
        let mut update = PopupUpdate::close_with_owner_redraw();
        update.result = handoff.result;
        self.apply_popup_update(target, update);

        if let Some((interpretation, modifiers)) = native_input {
            if let Some(key) = self.windows.key_for_native(owner) {
                if let Some(window) = self.windows.get_mut(&key) {
                    window.key_interpretation = interpretation;
                    window.modifiers = modifiers;
                }

                content_dispatch::dispatch_window_event(
                    &mut self.app,
                    key,
                    Event::ModifiersChanged(modifiers),
                );
            } else if let Some(popup) = self.popups.iter_mut().find(|popup| popup.id() == owner) {
                popup.window_state.key_interpretation = interpretation;
                popup.window_state.modifiers = modifiers;
                let update = popup.popup.handle_modifiers_changed(modifiers);
                self.apply_popup_update(owner, update);
            }
        }

        Some(owner)
    }

    pub(crate) fn sync_popup(&mut self, event_loop: &EventLoop) -> GuiResult<()> {
        for command in self.popup_commands.drain() {
            match command {
                PopupCommand::Open { popup } => {
                    let mut popup = popup.into_popup(
                        &self.fonts,
                        &self.appearance,
                        crate::interaction::scroll::wheel::GLIDES,
                    );

                    let native_owner = self.popup_native_owner(popup.owner_window_id());

                    if crate::runtime::application::WindowState::RETAINED_TEXT_STORE
                        && popup.wants_focus()
                    {
                        // A hosted popup can take logical focus without a
                        // native blur. Finish before prepare_open removes its
                        // predecessor, while the old document is addressable.
                        self.finish_native_composition(popup.owner_window_id());
                        self.deliver_native_input();
                    }
                    if !self.popups.prepare_open(
                        popup.owner_window_id(),
                        popup.accepts_owner_input(),
                        |entry| entry.popup.accepts_owner_input(),
                    ) {
                        continue;
                    }

                    // A queued open can outlive its owner. Never attach a missing
                    // parent or construct an orphan popup; a missing owner also
                    // resolves to no native owner above.
                    let Some((parent, parent_state)) =
                        self.parent_window_for_id(popup.owner_window_id())
                    else {
                        continue;
                    };

                    // A parent without a native handle cannot anchor a popup;
                    // skip this open rather than failing the whole sync.
                    if let Err(error) = parent.window().window_handle() {
                        diagnostics::report(format_args!(
                            "Cannot open popup for {:?}: parent handle unavailable: {error}",
                            popup.owner_window_id()
                        ));
                        continue;
                    }

                    popup.inherit_menu_placement(
                        &parent_state.window,
                        self.popups
                            .iter()
                            .find(|entry| entry.id() == popup.owner_window_id())
                            .map(|entry| &entry.popup),
                        self.appearance.get(),
                    );
                    popup.prepare(&self.fonts)?;
                    let Some(window) = event_loop.create_popup(
                        &popup.spec(self.context.surface_requirements(), native_owner),
                        parent.window(),
                    )?
                    else {
                        // A dismissed opening never enters the hierarchy. Release
                        // its parent's pending submenu so it can be opened again.
                        if let Some(owner) = self
                            .popups
                            .iter_mut()
                            .find(|entry| entry.id() == popup.owner_window_id())
                            && owner.popup.child_closed(&popup)
                        {
                            owner.window_state.request_redraw();
                        }
                        continue;
                    };
                    // Acquire before presentation can fail. On error/unwind this
                    // guard releases the new window before its retained ancestry.
                    let lifetime = WindowLifetime::new(window.clone(), Some(parent));
                    // Observe focus before applying native styling. Record the actual
                    // token after styling and notify content before accessibility
                    // and presentation are attached to the new native window.
                    popup.observe_opened_focus(popup_opening_focus(
                        window.window_handle().map(|handle| handle.as_raw()),
                        window.uses_popup_grab(),
                    ));
                    let theme = popup.opening_theme(self.appearance.get());
                    let has_material =
                        apply_popup_window_appearance(&window, popup.border_radius(), theme);
                    let native_handle = popup_window_handle(&window);
                    let owner_for_children = popup.owner_for_children(native_owner, native_handle);
                    let handle = WindowHandle::new(window);
                    popup.content_opened(&handle);
                    // Popups publish trees like application windows do, so
                    // assistive technology can read and act on menus and lists.
                    let mut accessibility = AccessibilityWindowState::new(
                        handle.native(),
                        AccessibilityTarget::Popup(Arc::new(())),
                        event_loop.waker(),
                        self.accessibility_events.clone(),
                    )?;
                    accessibility.sync_window_bounds(handle.native());
                    let mut window_state = WindowState::for_popup(
                        &self.context,
                        handle,
                        Some(accessibility),
                        has_material && popup_material_needs_transparency(),
                        &self.preferences,
                        &self.scroll_input,
                        event_loop.waker(),
                    )?;
                    window_state.observe_editing(&self.native_application)?;

                    let visible = parent_state
                        .accessibility
                        .as_ref()
                        .and_then(|owner| popup.source_id().visible(&owner.popup_changed));

                    if NativeApplication::supports_menu_bar()
                        && window_state.window.native().has_focus()
                    {
                        self.focused_window = Some(window_state.id());
                    }

                    window_state.sync_cursor_icon(popup.cursor_icon());
                    if !OWNER_HOSTS_POPUP_INPUT {
                        let hint = popup
                            .ime_cursor_area()
                            .map_or(ImeHint::NONE, |area| area.hint);
                        window_state.sync_ime_allowed(popup.ime_allowed(), hint);
                    }
                    // Native styles and presentation resources are now ready.
                    // Show immediately; the first frame follows the same redraw
                    // and frame-admission path as every subsequent frame.
                    let popup = self.popups.insert(PopupState {
                        _visible: visible,
                        popup,
                        native_handle,
                        owner_for_children,
                        has_material,
                        window_state,
                        lifetime,
                    });
                    show_popup_window(
                        popup.window_state.window.native(),
                        popup.native_handle,
                        popup.popup.wants_focus(),
                    );
                    popup.window_state.request_redraw();

                    // Once shown, a submenu is where its backend placed it,
                    // which its parent menu needs for the safe triangle.
                    let owner = popup.popup.owner_window_id();
                    let source = popup.popup.source_id().clone();
                    let window = popup.window_state.window.duplicate();

                    if let Some(parent) = self.popups.iter_mut().find(|entry| entry.id() == owner) {
                        parent.popup.child_opened(&source, &window);
                    }
                }
                PopupCommand::PickScreenColor { owner, source } => {
                    self.start_screen_pick(owner, source)
                }
                PopupCommand::Close { source_id } => {
                    self.popups
                        .close_matching(|popup| popup.popup.source_matches(&source_id));
                }
            }
        }

        self.sync_popup_membership();
        Ok(())
    }

    /// The native owner for a popup opened from `owner`: an ordinary window
    /// owns its popups itself, and a popup decides what it passes on.
    fn popup_native_owner(&self, owner: WindowId) -> Option<PopupHandle> {
        match self.popups.iter().find(|entry| entry.id() == owner) {
            Some(entry) => entry.owner_for_children,
            None => self
                .windows
                .values()
                .find(|window| window.id() == owner)
                .and_then(|window| popup_owner(window.window.native())),
        }
    }

    fn parent_window_for_id(
        &self,
        window_id: WindowId,
    ) -> Option<(WindowLifetime<NativeWindow>, &WindowState)> {
        self.windows
            .values()
            .find(|window| window.id() == window_id)
            .map(|window| {
                (
                    WindowLifetime::new(window.window.native().clone(), None),
                    window,
                )
            })
            .or_else(|| {
                self.popups
                    .iter()
                    .find(|popup| popup.id() == window_id)
                    .map(|popup| (popup.lifetime.clone(), &popup.window_state))
            })
    }

    fn remove_popup_subtree(&mut self, window_id: WindowId) {
        self.popups.close(window_id, PopupClose::Subtree);
    }

    pub(crate) fn process_pending_popup_focus_updates(&mut self) {
        let pending = self.popups.take_pending_focus();

        pending.resolve(
            self,
            Self::popup_hierarchy_has_interaction,
            Self::apply_popup_update,
        );
        self.sync_popup_membership();
    }

    // Queue the replacement before sampling the immediate wake deadline. Both
    // owner blur and popup blur must reach the same deferred-resolution boundary.
    pub(crate) fn defer_popup_focus_update(
        &mut self,
        popup_window_id: WindowId,
        update: PopupUpdate,
    ) {
        // Native screen selection deliberately takes focus outside the editor.
        // Its eventual result or cancellation resumes this very popup.
        if self
            .screen_pick
            .as_ref()
            .is_some_and(|pick| pick.owner == popup_window_id)
        {
            return;
        }
        self.popups.defer_focus(popup_window_id, update);
        self.frame_clock.defer_update(Instant::now());
    }

    pub(crate) fn sync_popup_ime_allowed(&mut self, window_id: WindowId) {
        if OWNER_HOSTS_POPUP_INPUT {
            if let Some(key) = self.host_for_popup(window_id) {
                self.sync_ime_allowed_for(key);
            }
            return;
        }

        let Some(popup) = self.popups.iter_mut().find(|popup| popup.id() == window_id) else {
            return;
        };

        let ime_allowed = popup.popup.ime_allowed();
        let hint = popup
            .popup
            .ime_cursor_area()
            .map_or(ImeHint::NONE, |area| area.hint);
        // The same lease as for windows: a focused field with a published
        // native body edits in the platform's text view; everything else
        // keeps winit's input method.
        let editing = if crate::platform::controls::text_editor::SUPPORTED && ime_allowed {
            popup.popup.editing()
        } else {
            None
        };
        popup
            .window_state
            .sync_text_editor(editing, ime_allowed, hint);
    }

    pub(crate) fn sync_popup_ime_cursor_area(&mut self, window_id: WindowId) {
        if OWNER_HOSTS_POPUP_INPUT {
            if let Some(key) = self.host_for_popup(window_id) {
                self.sync_ime_cursor_area_for(key);
            }
            return;
        }

        let Some(popup) = self.popups.iter_mut().find(|popup| popup.id() == window_id) else {
            return;
        };

        let content = popup.popup.ime_cursor_area();
        let surrounding = content.as_ref().and_then(|area| area.surrounding.clone());
        popup
            .window_state
            .sync_ime_cursor_area(content.and_then(sanitize_ime_cursor_area), surrounding);
    }

    pub(crate) fn sync_popup_cursor_icon(&mut self, window_id: WindowId) {
        let Some(popup) = self.popups.iter_mut().find(|popup| popup.id() == window_id) else {
            return;
        };
        popup
            .window_state
            .sync_cursor_icon(popup.popup.cursor_icon());
    }

    /// Keyboard modality is independent of native focus: editable suggestions
    /// route list keys while their owner's view retains its input-method client.
    pub(crate) fn topmost_input_popup_descendant(
        &self,
        owner_window_id: WindowId,
    ) -> Option<WindowId> {
        self.popups
            .input_target(owner_window_id, |popup| popup.popup.accepts_owner_input())
    }

    pub(crate) fn topmost_focusable_popup_descendant(
        &self,
        owner_window_id: WindowId,
    ) -> Option<WindowId> {
        self.popups
            .input_target(owner_window_id, |popup| popup.popup.wants_focus())
    }

    pub(crate) fn forward_modifiers_to_popup(
        &mut self,
        owner_window_id: WindowId,
        modifiers: ModifiersState,
    ) -> bool {
        let target = self.topmost_input_popup_descendant(owner_window_id);
        input::forward_modifiers(
            self,
            target,
            |this, id| {
                this.popups
                    .iter()
                    .find(|popup| popup.id() == id)
                    .is_some_and(|popup| popup.popup.retains_owner_focus())
            },
            move |this, popup_window_id| this.popup_modifiers_changed(popup_window_id, modifiers),
            Self::apply_popup_update,
        )
    }

    /// Native and owner-forwarded modifiers must update the same snapshot used
    /// by pointer interpretation, before popup controls receive the change.
    pub(crate) fn popup_modifiers_changed(
        &mut self,
        popup_window_id: WindowId,
        modifiers: ModifiersState,
    ) -> PopupUpdate {
        self.popups
            .iter_mut()
            .find(|popup| popup.id() == popup_window_id)
            .map(|popup| {
                popup.window_state.modifiers = modifiers;
                popup.popup.handle_modifiers_changed(modifiers)
            })
            .unwrap_or_else(PopupUpdate::none)
    }

    pub(crate) fn forward_keyboard_input_to_popup(
        &mut self,
        owner_window_id: WindowId,
        event: &KeyEvent,
    ) -> bool {
        let target = self.topmost_input_popup_descendant(owner_window_id);
        input::forward(
            self,
            target,
            |this, id| this.popup_keyboard_input(id, event),
            Self::finish_popup_input_update,
        )
    }

    fn popup_keyboard_input(&mut self, id: WindowId, event: &KeyEvent) -> PopupUpdate {
        self.popups
            .iter_mut()
            .find(|popup| popup.id() == id)
            .map_or_else(PopupUpdate::none, |popup| {
                popup.popup.keyboard_event(
                    event,
                    &popup.window_state.window,
                    popup.window_state.modifiers,
                )
            })
    }

    pub(crate) fn forward_ime_to_popup(&mut self, owner_window_id: WindowId, event: Ime) -> bool {
        let target = self.topmost_focusable_popup_descendant(owner_window_id);
        input::forward(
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

    pub(crate) fn finish_popup_input_update(
        &mut self,
        popup_window_id: WindowId,
        update: PopupUpdate,
    ) {
        input::finish_input_update(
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
        // Menu actions belong to the opener of the menu chain. A widget panel
        // can own such a chain just like an application window. Capture its
        // boundary before closing anything, and only walk it for those events
        // that actually consume it.
        let group = (update.close == PopupClose::Hierarchy
            || matches!(update.result, Some(PopupValue::Menu(_))))
        .then(|| {
            self.popups.root(popup_window_id, |id| {
                self.windows.contains_native(id)
                    || self
                        .popups
                        .iter()
                        .any(|entry| entry.id() == id && entry.popup.hosts_controls())
            })
        })
        .flatten();
        let (close_id, scope) = match (update.close, group) {
            (PopupClose::Hierarchy, Some(root)) if !self.windows.contains_native(root.owner_id) => {
                (root.popup_id, PopupClose::Subtree)
            }
            _ => (popup_window_id, update.close),
        };
        let result_target = update.result.and_then(|value| {
            let target_id = if matches!(value, PopupValue::Menu(_)) {
                group?.popup_id
            } else {
                popup_window_id
            };

            let popup = self.popups.iter().find(|popup| popup.id() == target_id)?;
            Some((
                popup.popup.owner_window_id(),
                PopupResult::new(popup.popup.source_id().clone(), value),
            ))
        });

        let owner_window_needs_redraw = delivery::close_then_deliver(
            self,
            result_target,
            |this| this.popups.close(close_id, scope),
            |this, (owner, result)| this.deliver_popup_result(owner, &result),
        );

        if update.redraw_popup {
            self.request_popup_redraw(popup_window_id);
            // What changed on screen may change what assistive technology
            // reads, such as the selected row. Nothing is built while no
            // screen reader asked for the popup's tree.
            self.sync_popup_accessibility(popup_window_id);
        }

        if (update.redraw_owner || owner_window_needs_redraw)
            && let Some(owner_window_id) = owner_window_id
        {
            self.request_any_window_redraw_by_id(owner_window_id);
        }
    }

    fn deliver_popup_result(&mut self, owner: WindowId, result: &crate::PopupResult) -> bool {
        if let Some(key) = self.windows.key_for_native(owner) {
            let redraw = content_dispatch::dispatch_popup_result(&mut self.app, key, result);
            // A result can replace an edited field's value. The native editor
            // then needs the new value and selection as its seed again.
            if redraw
                && self
                    .windows
                    .get(&key)
                    .is_some_and(|window| window.text_editor.active())
            {
                self.sync_ime_allowed_for(key);
            }
            redraw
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
        event_loop: &EventLoop,
        popup_window_id: WindowId,
        event: WindowEvent,
    ) -> GuiResult<()> {
        // A widget panel acts as an opener like an ordinary window. Menu
        // surfaces keep their own navigation when they receive a key directly,
        // including moving the parent selection while a submenu is visible.
        let panel_input = matches!(
            &event,
            WindowEvent::Keyboard(_)
                | WindowEvent::ModifiersChanged(_)
                | WindowEvent::Ime(_)
                | WindowEvent::Focused(false)
        ) && self
            .popups
            .iter()
            .any(|popup| popup.id() == popup_window_id && popup.popup.hosts_controls());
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
            if panel_input && matches!(event, WindowEvent::Focused(false)) && update.should_close()
            {
                // Opening the child may cause this blur. Resolve it after the
                // native focus handoff, just as for an ordinary opener.
                self.defer_popup_focus_update(child_popup_id, update);
            } else {
                self.apply_popup_update(child_popup_id, update);
            }
        }

        // Content never sees touch and pen buttons; see `ends_at_modal_guard`.
        if windows::ends_at_modal_guard(&event) {
            self.sync_windows(event_loop)?;
            return Ok(());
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
                    .map(|popup| {
                        if !focused {
                            popup.window_state.label_tooltip.suspend();
                        }
                        popup.popup.handle_focused(focused)
                    })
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
                if !panel_input || !self.forward_modifiers_to_popup(popup_window_id, modifiers) {
                    let update = self.popup_modifiers_changed(popup_window_id, modifiers);
                    self.apply_popup_update(popup_window_id, update);
                }
            }
            WindowEvent::PointerMoved(position) => {
                self.popup_pointer_moved(popup_window_id, position);
            }
            WindowEvent::PointerLeft => {
                self.popup_pointer_left(popup_window_id);
            }
            WindowEvent::MouseInput {
                state,
                button,
                position,
            } => {
                self.popup_mouse_input(popup_window_id, state, button, position);
            }
            WindowEvent::MouseWheel {
                delta,
                phase,
                source,
            } => {
                self.popup_mouse_wheel(popup_window_id, delta, phase, source);
            }
            WindowEvent::Keyboard(event) => {
                // Some compositors keep focus on the parent's surface while its
                // child list is open. Route that key to the same input target
                // as a key received by the ordinary owner window.
                if !panel_input || !self.forward_keyboard_input_to_popup(popup_window_id, &event) {
                    let update = self.popup_keyboard_input(popup_window_id, &event);
                    self.finish_popup_input_update(popup_window_id, update);
                }
            }
            WindowEvent::Ime(event) => {
                let target = if panel_input {
                    self.topmost_focusable_popup_descendant(popup_window_id)
                        .unwrap_or(popup_window_id)
                } else {
                    popup_window_id
                };
                let update = self
                    .popups
                    .iter_mut()
                    .find(|popup| popup.id() == target)
                    .map(|popup| popup.popup.handle_ime(event))
                    .unwrap_or_else(PopupUpdate::none);
                self.finish_popup_input_update(target, update);
            }
            WindowEvent::Resized(size) => {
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
            WindowEvent::ScaleFactorChanged(scale_factor) => {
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
                    .is_some_and(|window| window.window.native().has_focus())
            },
            |popup| popup.window_state.window.native().has_focus(),
            |popup| popup.window_state.current_cursor_position.is_some(),
        )
    }

    fn top_level_owner_window_id(&self, popup_window_id: WindowId) -> Option<WindowId> {
        self.popups
            .root(popup_window_id, |id| self.windows.contains_native(id))
            .map(|root| root.owner_id)
    }
}

impl PopupWindow {
    /// Combine content placement with the native owner and presenter negotiated
    /// by the runner. The borrowed content view never owns either resource.
    pub(crate) fn spec(
        &self,
        surface: SurfaceRequirements,
        native_owner: Option<PopupHandle>,
    ) -> PopupSpec {
        let placement = self.placement();
        PopupSpec {
            role: placement.role,
            wants_focus: placement.wants_focus,
            logical_size: placement.logical_size,
            anchor: placement.anchor,
            screen_position: placement.screen_position,
            native_owner,
            surface,
        }
    }

    /// Classify the owner's window event for the dismissal policy.
    pub(crate) fn handle_owner_event(&mut self, event: &WindowEvent) -> PopupUpdate {
        let input = match event {
            WindowEvent::Ime(Ime::Preedit(text, _) | Ime::Commit(text)) if !text.is_empty() => {
                OwnerInput::TextComposition
            }
            WindowEvent::Focused(false) => OwnerInput::FocusLost,
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                ..
            }
            | WindowEvent::FramePressed => OwnerInput::MousePress,
            _ => return PopupUpdate::none(),
        };

        self.handle_owner_input(input)
    }
}
