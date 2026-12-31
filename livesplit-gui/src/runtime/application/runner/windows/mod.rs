//! Ordinary-window creation, modal policy, input and application-state synchronization.
//!
//! The runner owns storage and calls application hooks in a fixed order. This
//! module does not implement presentation or popup content. Native handles and Rc
//! windows stay on the UI thread; native ownership, alpha capability and modality
//! policy delegate through the lower window facade without changing call order.

pub(crate) mod removal;

use crate::{
    WindowDefinition, WindowKey,
    host::file_chooser::ModalState,
    interaction::{
        bindings,
        events::{ImeHint, ModifiersState, Navigation, NavigationAvailability},
    },
    platform::{
        backend::{EventLoop, NativeWindow},
        controls::text_editor,
        desktop::application::Session as NativeApplication,
        window::{
            activates_on_show, center_owned_window, presenter_uses_transparency,
            preserve_window_alpha, sync_modal_window_states,
        },
        windowing::{
            EventLoopOps, NativeWindowOps, WindowEvent, WindowSpec, handles::WindowHandle,
        },
    },
    runtime::application::{
        Application, GuiResult, Runner, WindowState,
        accessibility_bridge::{AccessibilityTarget, AccessibilityWindowState},
        content_dispatch,
        runner::windows::removal as window_removal,
        windows::state::{WindowStateOptions, sanitize_ime_cursor_area},
    },
    widgets::Event,
};
use dpi::{LogicalSize, PhysicalSize};
use raw_window_handle::HasDisplayHandle;
use std::{collections::HashSet, io};

impl<A: Application> Runner<A> {
    pub(crate) fn sync_windows(&mut self, event_loop: &EventLoop) -> GuiResult<()> {
        // Lifecycle requests may create confirmations or replace logical
        // content. Drain before taking the desired-window snapshot, not during
        // redraw aggregation after that snapshot has already been reconciled.
        let reopen = self.deliver_native_requests(event_loop)?;
        self.app.on_lifecycle_work();

        if self.finish_native_quit() {
            // Keep the loop alive until the main-queue native reply can run
            // outside this callback. No new ordinary or popup windows may open.
            if !self.native_application.termination_pending() {
                event_loop.exit();
            }

            return Ok(());
        }

        let desired_windows = self.app.windows();
        let desired_keys = desired_windows
            .iter()
            .map(|window| window.key)
            .collect::<HashSet<_>>();

        let existing_keys = self.windows.keys().copied().collect::<Vec<_>>();

        for key in existing_keys {
            if !desired_keys.contains(&key) {
                self.remove_window(key);
                self.app.on_window_closed(key);
            }
        }

        for definition in desired_windows {
            if let Some(existing) = self.windows.get_mut(&definition.key) {
                update_window(existing, definition, &self.native_modal);
            } else {
                self.open_window(event_loop, definition)?;
            }
        }

        self.native_application
            .sync_background_activity(|| self.app.requires_background_activity());
        self.sync_modal_window_states();
        self.sync_popup(event_loop)?;

        if reopen && let Some(key) = self.app.on_reopen() {
            let key = self.deepest_modal_blocker(key).unwrap_or(key);

            if let Some(window) = self.windows.get(&key) {
                self.native_application.activate(window.window.native());
            }
        }

        if NativeApplication::supports_menu_bar() {
            self.native_application.sync_editing(self.focused_editing());
            self.native_application.sync_menu(self.app.menu_bar());
        }

        if self.windows.is_empty()
            && self.popups.is_empty()
            && !self.native_application.termination_pending()
        {
            event_loop.exit();
        }

        Ok(())
    }

    /// Create the native window for a definition the application has just
    /// added, introduce it to the application, then show and register it. If
    /// the application's callback fails, the window is neither shown nor
    /// registered.
    fn open_window(
        &mut self,
        event_loop: &EventLoop,
        definition: WindowDefinition,
    ) -> GuiResult<()> {
        let title = definition.title.clone();
        let theme = definition.theme;
        let window_level = definition.window_level;
        let preserve_alpha = preserve_window_alpha(definition.transparent, || {
            event_loop.display_handle().map(|handle| handle.as_raw())
        });
        // Application windows always ask to be activated when shown.
        let activate = activates_on_show(true, definition.modal);
        let owner = definition
            .owner
            .and_then(|owner| self.windows.get(&owner))
            .map(|owner| owner.window.native().clone());
        let window = event_loop.create_window(&WindowSpec {
            definition: &definition,
            owner: owner.as_ref(),
            // Only the presenter's alpha preservation asks the native
            // window for transparency; Windows presentation manages its
            // own composition styles for transparent content.
            transparent: preserve_alpha,
            surface: self.context.surface_requirements(),
        })?;

        let accessibility = AccessibilityWindowState::new(
            &window,
            AccessibilityTarget::Window(definition.key),
            event_loop.waker(),
            self.accessibility_events.clone(),
        )?;

        let mut state = WindowState::new(
            &self.context,
            WindowHandle::new(window),
            WindowStateOptions {
                owner: definition.owner,
                modal: definition.modal,
                title,
                theme,
                window_level,
                transparent: presenter_uses_transparency(definition.transparent),
                preserve_alpha,
                text_antialiasing: definition.text_antialiasing,
            },
            Some(accessibility),
            &self.preferences,
            &self.scroll_input,
            event_loop.waker(),
        )?;

        // Content learns of the window once its state exists, so the
        // modal host shares the level this state tracks.
        self.app
            .on_window_opened(definition.key, state.modal_host(self.native_modal.clone()))?;
        state.observe_editing(&self.native_application)?;
        state.set_navigation(definition.navigation);

        if NativeApplication::supports_menu_bar() && state.window.native().has_focus() {
            self.focused_window = Some(state.id());
        }

        if let Some(accessibility) = state.accessibility.as_mut() {
            // Supply the initial bounds before a client can query the
            // visible window. Move and resize events keep them current.
            accessibility.sync_window_bounds(state.window.native());
        }

        content_dispatch::resized(
            &mut self.app,
            definition.key,
            LogicalSize::new(
                state.size.0 as f64 / state.scale_factor,
                state.size.1 as f64 / state.scale_factor,
            ),
            state.scale_factor,
        );

        let hint = content_dispatch::ime_cursor_area(&self.app, definition.key)
            .map_or(ImeHint::NONE, |area| area.hint);

        state.sync_ime_allowed(
            content_dispatch::ime_allowed(&self.app, definition.key),
            hint,
        );

        state.sync_cursor_icon(content_dispatch::cursor_icon(&self.app, definition.key));

        if let Some(owner) = definition.owner.and_then(|owner| self.windows.get(&owner)) {
            // Owned dialog-style windows otherwise fall back to the platform default
            // placement, which is often the top-left corner. Centering them on the
            // owner matches expected desktop dialog behavior and keeps the policy in
            // the shared window runner instead of per-dialog widgets.
            center_owned_window(state.window.native(), owner.window.native());
        }

        state.window.native().set_visible(true);

        if activate {
            state.window.native().focus_window();
        }

        state.request_redraw();
        // Reconciliation already excludes duplicate logical keys, and the
        // windowing backend gives live windows unique IDs. Reject a
        // violated invariant without replacing an existing owner or
        // leaving either index half-published.
        self.windows.insert(definition.key, state).map_err(|_| {
            io::Error::other("window registration requires unique logical and native identities")
        })?;

        Ok(())
    }

    fn remove_window(&mut self, key: WindowKey) {
        let removed = self.windows.remove(&key, |window| {
            self.popups.close_owned(window.id());
        });

        window_removal::finish(
            self,
            removed,
            |this, window| {
                if let Some(owner) = window.owner {
                    let target = this.deepest_modal_blocker(owner).unwrap_or(owner);

                    if let Some(owner_window) = this.windows.get(&target) {
                        owner_window.window.native().focus_window();
                    }
                }
            },
            Self::sync_modal_window_states,
        );
    }

    /// Share title-bar and native-menu policy without recursively reconciling
    /// windows while the lifecycle mailbox is already being drained.
    pub(crate) fn request_window_close(&mut self, key: WindowKey) {
        if self.app.on_window_close_requested(key) {
            self.remove_window(key);
            self.app.on_window_closed(key);
        }
    }

    fn sync_modal_window_states(&self) {
        sync_modal_window_states(
            || {
                self.windows
                    .iter()
                    .map(|(key, window)| (*key, window.window.native()))
            },
            |key| self.deepest_modal_blocker(key).is_none(),
        );

        // Native scroll and switch hosts see input before the windowing
        // backend delivers it, so they apply the same policy: a blocked
        // window passes it on to the modal guard in `handle_window_event`,
        // which refocuses the dialog.
        for (&key, window) in self.windows.iter() {
            let blocked = self.deepest_modal_blocker(key).is_some();
            window.scroll_host.set_input_blocked(blocked);
            window.switch_host.set_input_blocked(blocked);
        }
    }

    fn deepest_modal_blocker(&self, key: WindowKey) -> Option<WindowKey> {
        let mut current = key;
        let mut blocker = None;

        loop {
            let next = self.windows.iter().find_map(|(candidate_key, candidate)| {
                (candidate.modal && candidate.owner == Some(current)).then_some(*candidate_key)
            });
            let Some(next) = next else {
                return blocker;
            };
            blocker = Some(next);
            current = next;
        }
    }

    pub(crate) fn blocked_dialog_target(&self, key: WindowKey) -> Option<NativeWindow> {
        let blocker = self.deepest_modal_blocker(key)?;
        self.windows
            .get(&blocker)
            .map(|window| window.window.native().clone())
    }

    pub(crate) fn sync_ime_allowed_for(&mut self, key: WindowKey) {
        if let Some(popup) = self.hosted_popup(key) {
            let allowed = popup.popup.ime_allowed();
            let editing = (WindowState::RETAINED_TEXT_STORE && allowed)
                .then(|| popup.popup.editing())
                .flatten();
            let geometry = popup.window_state.window.native().clone();
            if let Some(window) = self.windows.get_mut(&key) {
                window.sync_retained_text_service(editing.as_ref(), Some(&geometry));
            }
            return;
        }

        let ime_allowed = content_dispatch::ime_allowed(&self.app, key);
        let hint = if WindowState::RETAINED_TEXT_STORE {
            ImeHint::NONE
        } else {
            content_dispatch::ime_cursor_area(&self.app, key)
                .map_or(ImeHint::NONE, |area| area.hint)
        };
        // Which input method a focused field gets depends on the backend. On
        // macOS a field with a published native body leases the platform's
        // text view. On Windows a field must publish its text store for TSF
        // to attach; without one it gets no input method. With winit the
        // field's IME setting is passed to the backend's input method. A
        // window behind a modal dialog gets no lease, so if the backend
        // delivers presses on its fields, they reach the runner's modal guard
        // instead of a native editor.
        let editing = if (text_editor::SUPPORTED || WindowState::RETAINED_TEXT_STORE)
            && ime_allowed
            && self.deepest_modal_blocker(key).is_none()
        {
            self.app.content(key).and_then(|content| content.editing())
        } else {
            None
        };
        let Some(window) = self.windows.get_mut(&key) else {
            return;
        };

        window.sync_text_editor(editing, ime_allowed, hint);
    }

    pub(crate) fn sync_ime_cursor_area_for(&mut self, key: WindowKey) {
        if WindowState::RETAINED_TEXT_STORE {
            // TSF asks the store for a range when needed. Building a surrounding
            // text excerpt on each caret move would duplicate that work.
            return;
        }
        let content = content_dispatch::ime_cursor_area(&self.app, key);
        let Some(window) = self.windows.get_mut(&key) else {
            return;
        };

        let surrounding = content.as_ref().and_then(|area| area.surrounding.clone());
        window.sync_ime_cursor_area(content.and_then(sanitize_ime_cursor_area), surrounding);
    }

    pub(crate) fn sync_cursor_icon_for(&mut self, key: WindowKey) {
        let cursor_icon = content_dispatch::cursor_icon(&self.app, key);

        if let Some(window) = self.windows.get_mut(&key) {
            window.sync_cursor_icon(cursor_icon);
        }
    }

    pub(crate) fn sync_accessibility_for(&mut self, key: WindowKey) {
        let Some(window) = self.windows.get_mut(&key) else {
            return;
        };

        let Some(accessibility) = window.accessibility.as_mut() else {
            return;
        };

        // Timer frames are frequent. Only build accessibility trees after the
        // adapter requests one, and stop again on deactivation; an inactive
        // screen reader must not cause widget-tree allocation on every frame.
        if !accessibility.active {
            return;
        }

        let logical_width = window.size.0 as f32 / window.scale_factor as f32;
        let logical_height = window.size.1 as f32 / window.scale_factor as f32;
        let Some(tree_state) = content_dispatch::accessibility_update(
            &mut self.app,
            key,
            &window.window,
            &self.fonts,
            logical_width,
            logical_height,
        ) else {
            return;
        };

        accessibility.publish(tree_state, window.scale_factor);
    }

    /// The window gained or lost native focus. Losing it forgets held
    /// modifiers, which the window will not see released, and suspends its
    /// label tooltip.
    fn window_focused(&mut self, key: WindowKey, focused: bool) {
        if !focused && let Some(window) = self.windows.get_mut(&key) {
            window.modifiers = Default::default();
            window.label_tooltip.suspend();
        }

        if content_dispatch::dispatch_window_event(
            &mut self.app,
            key,
            Event::WindowFocused(focused),
        ) {
            self.request_window_redraw(key);
        }

        self.sync_ime_allowed_for(key);
        self.sync_cursor_icon_for(key);
    }

    /// The window's drawable area changed size, in physical pixels.
    fn window_resized(&mut self, key: WindowKey, size: PhysicalSize<u32>) -> GuiResult<()> {
        if let Some(window) = self.windows.get_mut(&key) {
            window.resize_render_targets(size.width, size.height)?;
        }

        let scale_factor = self
            .windows
            .get(&key)
            .map_or(1.0, |window| window.scale_factor);

        content_dispatch::resized(
            &mut self.app,
            key,
            LogicalSize::new(
                size.width as f64 / scale_factor,
                size.height as f64 / scale_factor,
            ),
            scale_factor,
        );

        self.sync_cursor_icon_for(key);
        self.request_window_redraw(key);

        Ok(())
    }

    /// The window moved to a display with another scale factor, or the
    /// display's scale changed.
    fn window_scale_factor_changed(&mut self, key: WindowKey, scale_factor: f64) {
        if let Some(window) = self.windows.get_mut(&key) {
            window.scale_factor = scale_factor;
        }

        if let Some(window) = self.windows.get(&key) {
            content_dispatch::scale_factor_changed(
                &mut self.app,
                key,
                LogicalSize::new(
                    window.size.0 as f64 / scale_factor,
                    window.size.1 as f64 / scale_factor,
                ),
                scale_factor,
            );
        }

        self.sync_ime_cursor_area_for(key);
        self.sync_cursor_icon_for(key);
        self.request_window_redraw(key);
    }

    /// Ordinary keyboard and mouse events still belong to focused controls
    /// and popups unless this window actually has that history destination.
    fn history_input(&mut self, key: WindowKey, event: WindowEvent) -> WindowEvent {
        if !matches!(
            event,
            WindowEvent::Keyboard(_) | WindowEvent::MouseInput { .. }
        ) {
            return event;
        }
        let Some(window) = self.windows.get(&key) else {
            return event;
        };
        let Some(direction) = history_direction(
            &event,
            window.navigation,
            window.modifiers,
            || content_dispatch::ime_allowed(&self.app, key),
            || self.topmost_input_popup_descendant(window.id()).is_some(),
        ) else {
            return event;
        };

        // Even a release consumed by a command must finish pointer bookkeeping.
        if let WindowEvent::MouseInput {
            state,
            button,
            position,
        } = event
            && let Some(window) = self.windows.get_mut(&key)
        {
            window.pointer_button(state, button, position);
        }
        WindowEvent::Navigate(direction)
    }

    /// Menu selections can arrive after focus or modality changes. Check the
    /// originating window again and finish its current text composition before
    /// replacing any part of the editor. The caller reconciles windows once.
    pub(crate) fn navigate_window(&mut self, key: WindowKey, direction: Navigation) {
        let Some(window) = self.windows.get(&key) else {
            return;
        };
        let id = window.id();
        if !window.navigation.allows(direction)
            || self.native_modal.is_open()
            || self.blocked_dialog_target(key).is_some()
            || self.topmost_input_popup_descendant(id).is_some()
        {
            return;
        }
        self.finish_native_composition(id);
        self.deliver_native_input();
        if content_dispatch::dispatch_window_event(&mut self.app, key, Event::Navigate(direction)) {
            self.sync_ime_allowed_for(key);
            self.sync_cursor_icon_for(key);
            self.request_window_redraw(key);
        }
    }

    pub(crate) fn handle_window_event(
        &mut self,
        event_loop: &EventLoop,
        key: WindowKey,
        event: WindowEvent,
    ) -> GuiResult<()> {
        if let Some(dialog_window) = self.blocked_dialog_target(key)
            && should_block_for_modal_dialog(&event)
        {
            // Modal dialogs are first-class windows, so owner windows can still receive
            // native events on some platforms. Bounce focus back here before those events
            // reach application code to preserve window-modal behavior consistently.
            dialog_window.focus_window();
            return Ok(());
        }

        if ends_at_modal_guard(&event) {
            self.sync_windows(event_loop)?;
            return Ok(());
        }

        let event = self.history_input(key, event);
        match event {
            WindowEvent::CloseRequested => self.request_window_close(key),
            WindowEvent::Navigate(direction) => self.navigate_window(key, direction),
            WindowEvent::ToplevelDeactivated => {
                // Switching applications with the keyboard can deactivate the
                // toplevel while the compositor keeps its popup grab alive.
                if let Some(owner) = self.windows.get(&key) {
                    self.popups.close_owned(owner.id());
                    self.sync_popup_membership();
                }
            }
            WindowEvent::Focused(focused) => self.window_focused(key, focused),
            WindowEvent::ModifiersChanged(modifiers) => {
                if let Some(window) = self.windows.get_mut(&key) {
                    window.modifiers = modifiers;
                }

                let popup_owner_id = self.windows.get(&key).map(WindowState::id);

                if popup_owner_id
                    .is_some_and(|window_id| self.forward_modifiers_to_popup(window_id, modifiers))
                {
                    self.sync_windows(event_loop)?;
                    return Ok(());
                }

                content_dispatch::dispatch_window_event(
                    &mut self.app,
                    key,
                    Event::ModifiersChanged(modifiers),
                );
            }
            WindowEvent::PointerMoved(position) => {
                self.window_pointer_moved(key, position);
            }
            WindowEvent::PointerLeft => {
                self.window_pointer_left(key);
            }
            WindowEvent::MouseInput {
                state,
                button,
                position,
            } => {
                self.window_mouse_input(key, state, button, position);
            }
            WindowEvent::MouseWheel {
                delta,
                phase,
                source,
            } => {
                self.window_mouse_wheel(key, delta, phase, source);
            }
            WindowEvent::Keyboard(event) => {
                let popup_owner_id = self.windows.get(&key).map(WindowState::id);

                if popup_owner_id.is_some_and(|window_id| {
                    self.forward_keyboard_input_to_popup(window_id, &event)
                }) {
                    self.sync_windows(event_loop)?;
                    return Ok(());
                }

                let Some(window) = self.windows.get(&key) else {
                    return Ok(());
                };

                let native_window = window.window.duplicate();
                let widget_event = if bindings::context_menu_requested(&event, window.modifiers) {
                    Event::ContextMenu {
                        window: &native_window,
                    }
                } else {
                    Event::KeyboardInput(&event)
                };

                if content_dispatch::dispatch_window_event(&mut self.app, key, widget_event) {
                    if let Some(window) = self.windows.get_mut(&key) {
                        window.reset_caret_blink();
                    }

                    self.sync_ime_allowed_for(key);
                    self.request_window_redraw(key);
                }

                self.sync_cursor_icon_for(key);
            }
            WindowEvent::Ime(event) => {
                // The native field is the input client while it edits; root
                // view composition events belong to no retained field then.
                if self
                    .windows
                    .get(&key)
                    .is_some_and(|window| window.text_editor.active())
                {
                    return Ok(());
                }
                let popup_owner_id = self.windows.get(&key).map(WindowState::id);

                if popup_owner_id
                    .is_some_and(|window_id| self.forward_ime_to_popup(window_id, event.clone()))
                {
                    self.sync_windows(event_loop)?;
                    return Ok(());
                }

                if content_dispatch::dispatch_window_event(&mut self.app, key, Event::Ime(event)) {
                    if let Some(window) = self.windows.get_mut(&key) {
                        window.reset_caret_blink();
                    }

                    self.request_window_redraw(key);
                }

                self.sync_cursor_icon_for(key);
            }
            WindowEvent::Resized(size) => self.window_resized(key, size)?,
            WindowEvent::ScaleFactorChanged(scale_factor) => {
                self.window_scale_factor_changed(key, scale_factor);
            }
            WindowEvent::Occluded(occluded) => {
                if let Some(window) = self.windows.get_mut(&key) {
                    window.occluded = occluded;

                    if !occluded {
                        window.request_redraw();
                    }
                }
            }
            WindowEvent::RedrawRequested => {
                self.render_window(key)?;
            }
            WindowEvent::ThemeChanged(theme)
                if self.preferences.desktop_color_scheme().is_none() =>
            {
                self.app.on_system_theme_changed(Some(theme));
                self.apply_global_redraw_requests();
            }
            _ => {}
        }

        self.sync_windows(event_loop)?;
        self.apply_global_redraw_requests();
        Ok(())
    }
}

/// Leave inactive shortcuts and every popup-owned input with their usual
/// recipient. Looking up focus or popup ownership can walk a widget or
/// window tree, so only query them for input that needs that decision.
fn history_direction(
    event: &WindowEvent,
    navigation: NavigationAvailability,
    modifiers: ModifiersState,
    editing: impl FnOnce() -> bool,
    popup_open: impl FnOnce() -> bool,
) -> Option<Navigation> {
    if !navigation.back && !navigation.forward {
        return None;
    }
    let direction = match event {
        WindowEvent::Keyboard(press) => bindings::history_key(press, modifiers, editing),
        WindowEvent::MouseInput { state, button, .. } => bindings::history_button(*state, *button),
        _ => None,
    }?;
    (navigation.allows(direction) && !popup_open()).then_some(direction)
}

/// Bring an open window's native title, theme and level, and its recorded
/// owner and modality, in line with the application's current definition of
/// it. While a native modal is open, a level change is only recorded.
fn update_window(
    existing: &mut WindowState,
    definition: WindowDefinition,
    native_modal: &ModalState,
) {
    existing
        .window
        .native()
        .set_fullscreen_mode(definition.fullscreen_mode);
    existing.set_navigation(definition.navigation);
    existing.owner = definition.owner;
    existing.modal = definition.modal;

    if existing.current_title != definition.title {
        existing.window.native().set_title(&definition.title);
        existing.current_title = definition.title;
    }

    if existing.current_theme != definition.theme {
        existing.window.native().set_theme(definition.theme);
        existing.current_theme = definition.theme;
    }

    if existing.current_window_level.get() != definition.window_level {
        // A native modal keeps its owner lowered and restores the level
        // recorded here when it closes, so a change it would undo is only
        // recorded meanwhile.
        if !native_modal.is_open() {
            existing
                .window
                .native()
                .set_window_level(definition.window_level);
        }

        existing.current_window_level.set(definition.window_level);
    }
}

/// Activate a clicked window only when modal input rules allow it.
/// Note: The caller first applies the application-wide native modal guard; an owned
/// dialog (including its deepest nested child) blocks activation here as well.
pub(crate) fn activate_pointer_if_admitted(
    event: &WindowEvent,
    native_modal: bool,
    blocked: bool,
    activate: impl FnOnce(),
) {
    if !native_modal
        && !blocked
        && matches!(
            event,
            WindowEvent::MouseInput {
                state: crate::input::ElementState::Pressed,
                ..
            }
        )
    {
        activate();
    }
}

/// Whether the runner is done with `event` once the composition commit (see
/// `Runner::window_event`) and the modal guard have seen it, without the
/// window or popup handling that follows.
///
/// Touch and pen buttons are such events: content never sees them. They end
/// as winit's non-mouse buttons did before the runner had its own events,
/// after synchronizing the windows the composition commit may have changed,
/// and before pending global redraw requests are applied, which a later
/// event or frame applies instead.
pub(crate) fn ends_at_modal_guard(event: &WindowEvent) -> bool {
    matches!(event, WindowEvent::OtherPointerButton { .. })
}

/// Input that a native modal withholds from every window: what the user
/// does with a pointer or keyboard, and closing a window. Focus, modifier
/// and pointer-leave notifications pass, so windows still know their state
/// once the modal closed.
pub(crate) fn withheld_during_native_modal(event: &WindowEvent) -> bool {
    matches!(
        event,
        WindowEvent::CloseRequested
            | WindowEvent::ToplevelDeactivated
            | WindowEvent::FramePressed
            | WindowEvent::PointerMoved(_)
            | WindowEvent::MouseInput { .. }
            | WindowEvent::Navigate(_)
            | WindowEvent::OtherPointerButton { .. }
            | WindowEvent::MouseWheel { .. }
            | WindowEvent::Keyboard(_)
            | WindowEvent::Ime(_)
    )
}

fn should_block_for_modal_dialog(event: &WindowEvent) -> bool {
    matches!(
        event,
        WindowEvent::Focused(true)
            | WindowEvent::ModifiersChanged(_)
            | WindowEvent::FramePressed
            | WindowEvent::PointerMoved(_)
            | WindowEvent::PointerLeft
            | WindowEvent::MouseInput { .. }
            | WindowEvent::Navigate(_)
            | WindowEvent::OtherPointerButton { .. }
            | WindowEvent::MouseWheel { .. }
            | WindowEvent::Keyboard(_)
            | WindowEvent::Ime(_)
    )
}

#[cfg(test)]
mod tests {
    // Check that blocked clicks cannot activate a window and admitted clicks can.
    #[test]
    fn pointer_activation_obeys_native_and_owned_modal_guards() {
        use std::cell::Cell;
        let press = WindowEvent::MouseInput {
            state: ElementState::Pressed,
            button: MouseButton::Left,
            position: PhysicalPosition::new(10.0, 10.0),
        };
        let calls = Cell::new(0);
        for (native, owned) in [(true, false), (false, true), (true, true)] {
            super::activate_pointer_if_admitted(&press, native, owned, || {
                calls.set(calls.get() + 1)
            });
        }
        assert_eq!(calls.get(), 0);
        super::activate_pointer_if_admitted(&WindowEvent::Focused(true), false, false, || {
            calls.set(calls.get() + 1)
        });
        assert_eq!(calls.get(), 0);
        super::activate_pointer_if_admitted(&press, false, false, || calls.set(calls.get() + 1));
        assert_eq!(calls.get(), 1);
    }

    use crate::{
        interaction::events::{ElementState, MouseButton},
        runtime::application::runner::windows::*,
    };
    use dpi::PhysicalPosition;

    #[test]
    fn touch_and_pen_buttons_end_after_the_modal_guard() {
        for state in [ElementState::Pressed, ElementState::Released] {
            let event = WindowEvent::OtherPointerButton { state };
            assert!(should_block_for_modal_dialog(&event));
            assert!(ends_at_modal_guard(&event));
        }

        // Mouse buttons go on to the window or popup they press.
        assert!(!ends_at_modal_guard(&WindowEvent::MouseInput {
            state: ElementState::Pressed,
            button: MouseButton::Left,
            position: PhysicalPosition::new(1.0, 2.0),
        }));
    }

    #[test]
    fn presses_of_any_pointer_device_bring_a_blocking_dialog_forward() {
        assert!(should_block_for_modal_dialog(
            &WindowEvent::OtherPointerButton {
                state: ElementState::Pressed,
            }
        ));
        assert!(!should_block_for_modal_dialog(
            &WindowEvent::RedrawRequested
        ));
    }

    #[test]
    fn only_an_available_release_outside_an_input_popup_becomes_navigation() {
        let back = NavigationAvailability {
            back: true,
            forward: false,
        };
        for (state, button, popup, expected) in [
            (ElementState::Pressed, MouseButton::Back, false, None),
            (ElementState::Released, MouseButton::Forward, false, None),
            (ElementState::Released, MouseButton::Back, true, None),
            (
                ElementState::Released,
                MouseButton::Back,
                false,
                Some(Navigation::Back),
            ),
        ] {
            let event = WindowEvent::MouseInput {
                state,
                button,
                position: PhysicalPosition::new(1.0, 2.0),
            };
            assert_eq!(
                history_direction(
                    &event,
                    back,
                    ModifiersState::empty(),
                    || panic!("mouse navigation is independent of the caret"),
                    || popup
                ),
                expected
            );
        }
    }

    #[test]
    fn a_native_modal_withholds_input_but_not_state_notifications() {
        for event in [
            WindowEvent::CloseRequested,
            WindowEvent::Navigate(Navigation::Back),
            WindowEvent::ToplevelDeactivated,
            WindowEvent::PointerMoved(PhysicalPosition::new(1.0, 2.0)),
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                position: PhysicalPosition::new(1.0, 2.0),
            },
            WindowEvent::OtherPointerButton {
                state: ElementState::Released,
            },
        ] {
            assert!(withheld_during_native_modal(&event));
        }

        assert!(should_block_for_modal_dialog(&WindowEvent::Navigate(
            Navigation::Forward
        )));

        // A window that missed these would still believe it was unfocused,
        // hovered or had modifiers held once the chooser closed.
        for event in [
            WindowEvent::Focused(true),
            WindowEvent::Focused(false),
            WindowEvent::PointerLeft,
            WindowEvent::RedrawRequested,
        ] {
            assert!(!withheld_during_native_modal(&event));
        }
    }
}
