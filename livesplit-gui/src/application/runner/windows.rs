//! Ordinary-window creation, modal policy, input and application-state synchronization.
//!
//! The runner owns storage and calls application hooks in the original order. This
//! module does not implement presentation or popup content. Native handles and Rc
//! windows stay on the UI thread; inline platform decisions remain with their
//! unchanged methods until the phase-C backend facade exists.

use accesskit_xplat::Adapter as AccessKitAdapter;
use skia_safe::Point;
use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
    sync::Arc,
};
#[cfg(target_os = "windows")]
use winit::platform::windows::WindowExtWindows;
use winit::{
    dpi::LogicalSize,
    event::{ButtonSource, MouseScrollDelta, WindowEvent},
    event_loop::ActiveEventLoop,
    raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle},
    window::{ImeHint, Window},
};

use super::super::{
    Application, GuiResult, Runner, WindowKey, WindowState,
    accessibility_bridge::{AccessibilityHandler, AccessibilityWindowState},
    platform::{apply_platform_window_attributes, center_owned_window, native_owner_window},
    window_state::{WindowStateOptions, sanitize_ime_cursor_area},
};
use super::window_removal;

impl<A: Application> Runner<A> {
    pub(super) fn sync_windows(&mut self, event_loop: &dyn ActiveEventLoop) -> GuiResult<()> {
        let desired_windows = self.app.windows();
        let desired_keys = desired_windows
            .iter()
            .map(|window| window.key)
            .collect::<HashSet<_>>();

        let existing_keys = self.windows.keys().copied().collect::<Vec<_>>();
        for key in existing_keys {
            if !desired_keys.contains(&key) {
                if let Some(window) = self.windows.get(&key) {
                    self.close_popup_if_owner(window.id());
                }
                self.remove_window(key);
                self.app.on_window_closed(key);
            }
        }

        for definition in desired_windows {
            if let Some(existing) = self.windows.get_mut(&definition.key) {
                existing.owner = definition.owner;
                existing.modal = definition.modal;
                if existing.current_title != definition.attributes.title {
                    existing.window.set_title(&definition.attributes.title);
                    existing.current_title = definition.attributes.title.clone();
                }
                if existing.current_theme != definition.theme {
                    existing.window.set_theme(definition.theme);
                    existing.current_theme = definition.theme;
                }
                if existing.current_window_level != definition.window_level {
                    existing.window.set_window_level(definition.window_level);
                    existing.current_window_level = definition.window_level;
                }
                continue;
            }

            let owner_hwnd = definition.owner.and_then(|owner| {
                self.windows
                    .get(&owner)
                    .and_then(|window| native_owner_window(window.window.as_ref()))
            });
            let title = definition.attributes.title.clone();
            let theme = definition.theme;
            let window_level = definition.window_level;
            // Native alpha needs both an alpha-capable window and preserved
            // premultiplied pixels. Wayland uses its transparency hint (no opaque
            // region); X11 must request a depth-32 visual at window creation.
            // The software presenter then queries the actual buffer format so
            // X11's fallback to a depth-24 visual still uses the XRGB contract.
            // Windows retains its separate composition/layered-window path.
            let preserve_alpha = definition.transparent
                && event_loop.display_handle().is_ok_and(|handle| {
                    matches!(
                        handle.as_raw(),
                        RawDisplayHandle::Wayland(_)
                            | RawDisplayHandle::Xlib(_)
                            | RawDisplayHandle::Xcb(_)
                    )
                });
            let native_transparent = definition.attributes.transparent || preserve_alpha;
            let window_attributes = apply_platform_window_attributes(
                definition
                    .attributes
                    .with_transparent(native_transparent)
                    .with_theme(theme)
                    .with_window_level(window_level)
                    .with_visible(false),
                owner_hwnd,
                definition.show_in_taskbar,
            );
            let window: Rc<dyn Window> = event_loop
                .create_window(self.context.window_attributes(window_attributes))?
                .into();
            let accessibility = AccessibilityWindowState {
                adapter: AccessKitAdapter::with_combined_handler(
                    window.window_handle()?.as_raw(),
                    Arc::new(AccessibilityHandler {
                        key: definition.key,
                        window_id: window.id(),
                        proxy: event_loop.create_proxy(),
                        events: self.accessibility_events.clone(),
                    }),
                ),
                node_paths: HashMap::new(),
                active: false,
            };
            self.app.on_window_opened(definition.key, window.as_ref())?;
            let mut state = WindowState::new(
                &self.context,
                window,
                WindowStateOptions {
                    owner: definition.owner,
                    modal: definition.modal,
                    title,
                    theme,
                    window_level,
                    // This presenter flag selects Windows composition/layering;
                    // Wayland and X11 keep normal softbuffer surfaces with alpha intact.
                    transparent: cfg!(target_os = "windows") && definition.transparent,
                    preserve_alpha,
                },
                Some(accessibility),
            )?;
            if let Some(accessibility) = state.accessibility.as_mut() {
                // accesskit_xplat does not observe winit events itself. Seed
                // native bounds before showing the window; window events keep
                // bounds and focus current after creation.
                accessibility.sync_window_bounds(state.window.as_ref());
            }
            self.app.on_window_resized(
                definition.key,
                LogicalSize::new(
                    state.size.0 as f64 / state.scale_factor,
                    state.size.1 as f64 / state.scale_factor,
                ),
                state.scale_factor,
            )?;
            let hint = self
                .app
                .ime_cursor_area(definition.key)
                .map_or(ImeHint::NONE, |area| area.hint);
            state.sync_ime_allowed(self.app.ime_allowed(definition.key), hint);
            state.sync_cursor_icon(self.app.cursor_icon(definition.key));

            if let Some(owner) = definition.owner.and_then(|owner| self.windows.get(&owner)) {
                // Owned dialog-style windows otherwise fall back to the platform default
                // placement, which is often the top-left corner. Centering them on the
                // owner matches expected desktop dialog behavior and keeps the policy in
                // the shared window runner instead of per-dialog widgets.
                center_owned_window(state.window.as_ref(), owner.window.as_ref());
            }

            state.window.set_visible(true);
            if definition.modal {
                state.window.focus_window();
            }
            state.request_redraw();
            self.window_ids.insert(state.id(), definition.key);
            self.windows.insert(definition.key, state);
        }

        self.sync_modal_window_states();
        self.sync_popup(event_loop)?;

        if self.windows.is_empty() && self.popups.is_empty() {
            event_loop.exit();
        }

        Ok(())
    }

    fn remove_window(&mut self, key: WindowKey) {
        let removed = self.windows.remove(&key);
        window_removal::finish(
            self,
            removed,
            |this, window| {
                this.window_ids.remove(&window.id());
            },
            |this, window| {
                if let Some(owner) = window.owner {
                    let target = this.deepest_modal_blocker(owner).unwrap_or(owner);
                    if let Some(owner_window) = this.windows.get(&target) {
                        owner_window.window.focus_window();
                    }
                }
            },
            Self::sync_modal_window_states,
        );
    }

    fn sync_modal_window_states(&self) {
        #[cfg(target_os = "windows")]
        for (key, window) in &self.windows {
            // Native disabling keeps the owner from receiving accidental input while
            // a modal child dialog is open and matches normal desktop dialog behavior.
            window
                .window
                .set_enable(self.deepest_modal_blocker(*key).is_none());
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

    fn blocked_dialog_target(&self, key: WindowKey) -> Option<Rc<dyn Window>> {
        let blocker = self.deepest_modal_blocker(key)?;
        self.windows
            .get(&blocker)
            .map(|window| window.window.clone())
    }

    pub(super) fn sync_ime_allowed_for(&mut self, key: WindowKey) {
        let ime_allowed = self.app.ime_allowed(key);
        let hint = self
            .app
            .ime_cursor_area(key)
            .map_or(ImeHint::NONE, |area| area.hint);
        let Some(window) = self.windows.get_mut(&key) else {
            return;
        };
        window.sync_ime_allowed(ime_allowed, hint);
    }

    pub(super) fn sync_ime_cursor_area_for(&mut self, key: WindowKey) {
        let Some(window) = self.windows.get_mut(&key) else {
            return;
        };
        let area = self
            .app
            .ime_cursor_area(key)
            .and_then(sanitize_ime_cursor_area);
        window.sync_ime_cursor_area(area);
    }

    pub(super) fn sync_cursor_icon_for(&mut self, key: WindowKey) {
        let cursor_icon = self.app.cursor_icon(key);
        if let Some(window) = self.windows.get_mut(&key) {
            window.sync_cursor_icon(cursor_icon);
        }
    }

    pub(super) fn sync_accessibility_for(&mut self, key: WindowKey) {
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
        let Some(tree_state) = self.app.accessibility_tree(
            key,
            window.window.as_ref(),
            &self.font_manager,
            logical_width,
            logical_height,
        ) else {
            return;
        };

        let (tree_update, node_paths) = tree_state.into_parts();
        accessibility.node_paths = node_paths;
        accessibility.adapter.update_if_active(|| tree_update);
    }

    pub(super) fn handle_window_event(
        &mut self,
        event_loop: &dyn ActiveEventLoop,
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

        match event {
            WindowEvent::CloseRequested if self.app.on_window_close_requested(key) => {
                self.remove_window(key);
                self.app.on_window_closed(key);
            }
            WindowEvent::CloseRequested => {}
            WindowEvent::Focused(focused) => {
                if self.app.on_window_focused(key, focused) {
                    self.request_window_redraw(key);
                }
                self.sync_ime_allowed_for(key);
                self.sync_cursor_icon_for(key);
            }
            WindowEvent::ModifiersChanged(modifiers) => {
                let popup_owner_id = self.windows.get(&key).map(WindowState::id);
                if popup_owner_id.is_some_and(|window_id| {
                    self.forward_modifiers_to_popup(window_id, modifiers.state())
                }) {
                    self.sync_windows(event_loop)?;
                    return Ok(());
                }
                self.app.on_window_modifiers_changed(key, modifiers.state());
            }
            WindowEvent::PointerMoved { position, .. } => {
                let scale_factor = self
                    .windows
                    .get(&key)
                    .map_or(1.0, |window| window.scale_factor);
                let window = self.windows.get(&key).map(|window| window.window.clone());
                let position = Point::new(
                    position.x as f32 / scale_factor as f32,
                    position.y as f32 / scale_factor as f32,
                );
                if let Some(window_state) = self.windows.get_mut(&key) {
                    window_state.current_cursor_position = Some(position);
                }
                if window.as_ref().is_some_and(|window| {
                    self.app
                        .on_window_cursor_moved(key, window.as_ref(), position)
                }) {
                    self.request_window_redraw(key);
                }
                self.sync_cursor_icon_for(key);
            }
            WindowEvent::PointerLeft { .. } => {
                if let Some(window_state) = self.windows.get_mut(&key) {
                    window_state.current_cursor_position = None;
                }
                if self.app.on_window_cursor_left(key) {
                    self.request_window_redraw(key);
                }
                self.sync_cursor_icon_for(key);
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
                    .windows
                    .get(&key)
                    .map_or(1.0, |window| window.scale_factor);
                let window = self.windows.get(&key).map(|window| window.window.clone());
                let event_position = Point::new(
                    position.x as f32 / scale_factor as f32,
                    position.y as f32 / scale_factor as f32,
                );
                if let Some(window_state) = self.windows.get_mut(&key) {
                    // Wayland may clear hover state with `PointerLeft` during compositor-managed
                    // window moves, but the subsequent button press still contains valid
                    // surface-local coordinates. Prefer the position carried by the button event
                    // so clicks like "move the window, then right click" don't require an extra
                    // motion event to rebuild the cache.
                    window_state.current_cursor_position = Some(event_position);
                }
                let position = Some(event_position);
                if window.as_ref().is_some_and(|window| {
                    self.app
                        .on_window_mouse_input(key, window.as_ref(), position, state, button)
                }) {
                    if let Some(window) = self.windows.get_mut(&key) {
                        window.reset_caret_blink();
                    }
                    self.sync_ime_allowed_for(key);
                    self.request_window_redraw(key);
                }
                self.sync_cursor_icon_for(key);
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let scale_factor = self
                    .windows
                    .get(&key)
                    .map_or(1.0, |window| window.scale_factor);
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
                if self.app.on_window_mouse_wheel(key, &adjusted_delta) {
                    self.request_window_redraw(key);
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                let popup_owner_id = self.windows.get(&key).map(WindowState::id);
                if popup_owner_id.is_some_and(|window_id| {
                    self.forward_keyboard_input_to_popup(window_id, &event)
                }) {
                    self.sync_windows(event_loop)?;
                    return Ok(());
                }
                if self.app.on_window_keyboard_input(key, &event) {
                    if let Some(window) = self.windows.get_mut(&key) {
                        window.reset_caret_blink();
                    }
                    self.sync_ime_allowed_for(key);
                    self.request_window_redraw(key);
                }
                self.sync_cursor_icon_for(key);
            }
            WindowEvent::Ime(event) => {
                let popup_owner_id = self.windows.get(&key).map(WindowState::id);
                if popup_owner_id
                    .is_some_and(|window_id| self.forward_ime_to_popup(window_id, event.clone()))
                {
                    self.sync_windows(event_loop)?;
                    return Ok(());
                }
                if self.app.on_window_ime(key, event) {
                    if let Some(window) = self.windows.get_mut(&key) {
                        window.reset_caret_blink();
                    }
                    self.request_window_redraw(key);
                }
                self.sync_cursor_icon_for(key);
            }
            WindowEvent::SurfaceResized(size) => {
                if let Some(window) = self.windows.get_mut(&key) {
                    window.resize_render_targets(size.width, size.height)?;
                }
                let scale_factor = self
                    .windows
                    .get(&key)
                    .map_or(1.0, |window| window.scale_factor);
                self.app.on_window_resized(
                    key,
                    LogicalSize::new(
                        size.width as f64 / scale_factor,
                        size.height as f64 / scale_factor,
                    ),
                    scale_factor,
                )?;
                self.sync_cursor_icon_for(key);
                self.request_window_redraw(key);
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                if let Some(window) = self.windows.get_mut(&key) {
                    window.scale_factor = scale_factor;
                }
                if let Some(window) = self.windows.get(&key) {
                    self.app.on_window_scale_factor_changed(
                        key,
                        LogicalSize::new(
                            window.size.0 as f64 / scale_factor,
                            window.size.1 as f64 / scale_factor,
                        ),
                        scale_factor,
                    )?;
                }
                self.sync_ime_cursor_area_for(key);
                self.sync_cursor_icon_for(key);
                self.request_window_redraw(key);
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
            WindowEvent::ThemeChanged(theme) => {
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

fn should_block_for_modal_dialog(event: &WindowEvent) -> bool {
    matches!(
        event,
        WindowEvent::Focused(true)
            | WindowEvent::ModifiersChanged(_)
            | WindowEvent::PointerMoved { .. }
            | WindowEvent::PointerLeft { .. }
            | WindowEvent::PointerButton { .. }
            | WindowEvent::MouseWheel { .. }
            | WindowEvent::KeyboardInput { .. }
            | WindowEvent::Ime(_)
    )
}
