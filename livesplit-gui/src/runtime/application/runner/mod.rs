//! Runner initialization and the event-loop callbacks the windowing backend drives.
//!
//! Window, popup and frame methods are grouped in child modules, while storage
//! stays in application. Callbacks coordinate wake publication and event dispatch.
//! Bulk teardown releases popup descendants before ordinary-window storage, using
//! the same resource-only operation as implicit runner destruction.

pub(crate) mod app_lifecycle;
pub(crate) mod teardown;

#[cfg(winit_backend)]
use crate::platform::backend::NativeWindow;
use crate::{
    BackgroundExecutor, FontContext, PopupCommandQueue, WindowId,
    appearance::theme::AppearanceHandle,
    diagnostics,
    graphics::text::{FontMgr, FontStyle},
    host::file_chooser::ModalState,
    interaction::events::{ElementState, Key, NamedKey},
    platform::{
        accessibility::Request,
        backend::EventLoop,
        controls::scroll_regions as scroll,
        desktop::{
            application::Session as NativeApplication, preferences::Monitor as PreferencesMonitor,
        },
        presentation::selected::RenderContext,
        windowing::{DragEvent, EventHandler, EventLoopOps, NativeWindowOps, WindowEvent},
    },
    runtime::application::{
        Application, FrameClock, FrameWakeScheduler, GuiResult, Runner, WindowState,
        accessibility_bridge::AccessibilityTarget,
        content_dispatch,
        runner::app_lifecycle::QuitFlow,
        windows::{registry::WindowRegistry, state::DropIndicator},
    },
    text::editor::{KillBuffer, TextInputContextMenuLabelsHandle},
};
use std::{error::Error, io, sync::Arc, time::Instant};

mod frames;
mod pointer;
pub(crate) mod popups;
mod text_commands;
mod windows;

pub(crate) use popups::PopupHierarchy;

impl<A: Application> Runner<A> {
    fn activate_clicked_window(&self, window_id: WindowId, event: &WindowEvent) {
        // Check whether this event is a mouse button press.
        let mouse_was_pressed = matches!(
            event,
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                ..
            }
        );

        // Moving the pointer or releasing a button should not activate a window.
        if !mouse_was_pressed {
            return;
        }

        // Find the application window for this native ID; skip popups and
        // windows that are no longer registered.
        let Some(window_key) = self.windows.key_for_native(window_id) else {
            return;
        };

        let native_dialog_is_open = self.native_modal.is_open();
        let window_is_blocked = self.blocked_dialog_target(window_key).is_some();

        windows::activate_pointer_if_admitted(
            event,
            native_dialog_is_open,
            window_is_blocked,
            || {
                if let Some(window) = self.windows.get(&window_key) {
                    window.window.native().activate_on_pointer_press();
                }
            },
        );
    }

    // Keep the independently owned service lifetimes explicit, instead of hiding
    // callbacks and teardown ordering inside a general runtime context.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        context: RenderContext,
        app: A,
        frame_wake_scheduler: FrameWakeScheduler,
        text_input_menu_labels: TextInputContextMenuLabelsHandle,
        appearance: AppearanceHandle,
        popup_commands: PopupCommandQueue,
        native_application: NativeApplication,
        preferences: PreferencesMonitor,
        executor: BackgroundExecutor,
    ) -> GuiResult<Self> {
        // Fonts can fail before Runner owns the fields. Moving the queue and
        // then the application into body locals makes that error path drop the
        // application first, then the queue, then the remaining parameters.
        // Left as parameters, they would drop in reverse declaration order,
        // the queue before the application whose widgets publish popup closes
        // into it (see `Content`). Keep both rebindings and their order.
        let popup_commands = popup_commands;
        popup_commands.set_tooltip_delay(preferences.tooltip_delay());
        let mut app = app;
        // Publish before on_fonts_ready builds the first tree. A notification
        // later uses the same callback, so new and mounted controls agree.
        if let Some(scheme) = preferences.desktop_color_scheme() {
            app.on_system_theme_changed(scheme.0);
        }

        app.on_text_scale_changed(preferences.text_scale());
        app.on_motion_changed(preferences.motion());
        app.on_contrast_changed(preferences.contrast());
        app.on_caret_width_changed(preferences.caret_width());
        let manager = FontMgr::new();
        let _typeface = manager
            .default_typeface(FontStyle::default())
            .ok_or_else(|| io::Error::other("failed to load a default typeface"))?;
        let fonts = FontContext::new(manager);
        // Warm the lazy font collection before callbacks; no collection borrow is retained.
        let _ = fonts.collection();
        app.on_fonts_ready(&fonts);

        Ok(Self {
            kill_buffer: KillBuffer::default(),
            focused_window: None,
            native_modal: ModalState::default(),
            context,
            accessibility_events: Arc::default(),
            frame_clock: FrameClock::new(frame_wake_scheduler),
            preferences,
            executor,
            screen_pick: None,
            scroll_input: scroll::Input::new(),
            native_application,
            native_quit: QuitFlow::default(),
            app,
            windows: WindowRegistry::default(),
            popups: PopupHierarchy::new(),
            fonts,
            text_input_menu_labels,
            appearance,
            popup_commands,
        })
    }

    fn handle_error(&self, event_loop: &EventLoop, error: Box<dyn Error>) {
        diagnostics::report(format_args!("{error}"));
        event_loop.exit();
    }

    fn refresh_preferences(&mut self, force: bool) {
        // A preference change can rebuild the widget tree, dropping toggles
        // and any native switch click they have not applied yet. Those clicks
        // happened first, so they are delivered before every refresh.
        self.deliver_native_input();

        let Some(update) = self.preferences.refresh(force) else {
            return;
        };

        if let Some(delay) = update.tooltip_delay {
            self.popup_commands.set_tooltip_delay(delay);
        }

        if let Some(scheme) = update.color_scheme {
            self.app.on_system_theme_changed(scheme.0);
        }

        if let Some(motion) = update.motion {
            self.app.on_motion_changed(motion);
        }

        if let Some(width) = update.caret_width {
            // Popups read the live appearance on paint too. Their fields and
            // composition stay mounted; no popup must close for a wider caret.
            self.app.on_caret_width_changed(width);
            self.request_all_window_redraws();
        }

        if update.contrast.is_some() || update.text_scale.is_some() {
            // Captured popup styles and native surface bounds belong to the
            // opening appearance. Close descendants before the owner rebuilds
            // its controls, including pending opens with the old geometry.
            drop(self.popup_commands.drain());
            self.popups.dismiss_all();
        }

        if let Some(scale) = update.text_scale {
            self.app.on_text_scale_changed(scale);
            self.request_all_window_redraws();
        }

        if let Some(contrast) = update.contrast {
            self.app.on_contrast_changed(contrast);
        }

        let Some(caret_blink) = update.caret_blink else {
            return;
        };

        let now = Instant::now();

        for (&key, window) in self.windows.iter_mut() {
            window.frame_clock.set_caret_blink(caret_blink, now);

            if content_dispatch::ime_allowed(&self.app, key)
                && window.frame_clock.caret_changed_at(now)
            {
                window.request_redraw();
            }
        }

        for popup in self.popups.iter_mut() {
            popup
                .window_state
                .frame_clock
                .set_caret_blink(caret_blink, now);

            if popup.popup.ime_allowed() && popup.window_state.frame_clock.caret_changed_at(now) {
                popup.window_state.request_redraw();
            }
        }
    }
}

impl<A: Application + 'static> EventHandler for Runner<A> {
    fn activation_changed(&mut self, active: bool) {
        self.app.on_activation_changed(active);
    }

    fn has_interactive_popup(&self) -> bool {
        !self.native_modal.is_open()
            && self
                .popups
                .iter()
                .any(|entry| entry.popup.accepts_owner_input())
    }

    fn dismiss_popups_if_outside(&mut self, target: Option<WindowId>) {
        if self.popups.is_empty() || self.native_modal.is_open() {
            return;
        }
        // Window-targeted presses already use normal widget and owner routing.
        // A destroyed popup can still be the last window the pointer entered.
        if target.is_some_and(|id| self.windows.contains_native(id) || self.popups.contains(id)) {
            return;
        }
        self.popups.dismiss_all();
        self.sync_popup_membership();
    }

    fn resumed(&mut self, event_loop: &EventLoop) {
        self.refresh_preferences(true);
        if self.preferences.desktop_color_scheme().is_none() {
            self.app.on_system_theme_changed(event_loop.system_theme());
        }
    }

    fn surfaces_ready(&mut self, event_loop: &EventLoop) {
        if let Err(error) = self.sync_windows(event_loop) {
            self.handle_error(event_loop, error);
            return;
        }

        self.apply_global_redraw_requests();
        self.request_all_window_redraws();
        self.sync_control_flow(event_loop, Instant::now());
    }

    fn surfaces_lost(&mut self) {
        self.release_surfaces();
    }

    fn about_to_wait(&mut self, event_loop: &EventLoop) {
        self.refresh_preferences(false);

        if let Err(error) = self.sync_windows(event_loop) {
            self.handle_error(event_loop, error);
            return;
        }

        self.apply_global_redraw_requests();

        // Presentation consumes the current frame permit. Before sleeping,
        // rearm readiness for any ongoing animation, including the Windows
        // compositor/DXGI paths. Proxy wakes alone cannot do this: the last
        // proxy wake preceded the redraw that consumed the permit.
        if let Err(error) = self.process_due_updates(event_loop) {
            self.handle_error(event_loop, error);
            return;
        }

        self.sync_control_flow(event_loop, Instant::now());
    }

    fn window_event(&mut self, event_loop: &EventLoop, window_id: WindowId, event: WindowEvent) {
        // A native modal, such as a file chooser, belongs to the whole
        // application: its answer continues a workflow that input to any
        // window could otherwise overtake. Where the chooser does not run a
        // nested event loop of its own, the event loop keeps delivering
        // input, so it is withheld here, before popups or content see it.
        if self.native_modal.is_open() && windows::withheld_during_native_modal(&event) {
            return;
        }

        self.activate_clicked_window(window_id, &event);

        // A press or a close commits an input method composition first, so its
        // text applies before the event. Native switch clicks and text edits
        // happened before this event, so they apply first too.
        if matches!(
            event,
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                ..
            } | WindowEvent::OtherPointerButton {
                state: ElementState::Pressed
            } | WindowEvent::CloseRequested
        ) || (WindowState::RETAINED_TEXT_STORE
            && (matches!(event, WindowEvent::Focused(false))
                || matches!(&event, WindowEvent::Keyboard(key)
                    if key.state == ElementState::Pressed
                        && key.logical_key == Key::Named(NamedKey::Tab))))
        {
            self.finish_native_composition(window_id);
        }
        self.deliver_native_input();

        let key_event = match &event {
            WindowEvent::Keyboard(event) => Some(event),
            _ => None,
        };
        let window_id = if let Some(event) = key_event {
            self.return_popup_key_to_owner(window_id, event)
                .unwrap_or(window_id)
        } else {
            window_id
        };

        if let WindowEvent::Focused(focused) = &event {
            if *focused {
                self.focused_window = Some(window_id);
            } else if self.focused_window == Some(window_id) {
                self.focused_window = None;
            }

            // An owned popup may gain/lose focus without a matching event for
            // its owner. Repaint retained selections after any native handoff;
            // these infrequent transitions never request continuous idle frames.
            for window in self.windows.values() {
                window.request_redraw();
            }
        }

        if let Some(event) = key_event {
            match self.dispatch_interpreted_key(event_loop, window_id, event) {
                Ok(true) => return,
                Ok(false) => {}
                Err(error) => {
                    self.handle_error(event_loop, error);
                    return;
                }
            }
        }

        if matches!(event, WindowEvent::Focused(true)) {
            self.refresh_preferences(true);
        }

        if let Some(popup) = self.popups.get_mut(window_id) {
            if let Some(accessibility) = popup.window_state.accessibility.as_mut() {
                accessibility.process_window_event(popup.window_state.window.native(), &event);
            }

            if let Err(error) = self.handle_popup_event(event_loop, window_id, event) {
                self.handle_error(event_loop, error);
            }

            return;
        }

        if let Some((popup_window_id, update)) =
            self.owned_popup_update(window_id, |popup| popup.handle_owner_event(&event))
        {
            if matches!(event, WindowEvent::Focused(false)) && update.should_close() {
                // Backends may transfer native focus within the hierarchy.
                // Wait until its native focus observations have settled.
                self.defer_popup_focus_update(popup_window_id, update);
            } else {
                self.apply_popup_update(popup_window_id, update);
            }
        }

        let Some(key) = self.windows.key_for_native(window_id) else {
            return;
        };

        if let Some(window) = self.windows.get_mut(&key)
            && let Some(accessibility) = window.accessibility.as_mut()
        {
            if let (Some(target), WindowEvent::Focused(focused)) = (window.hosted_popup, &event) {
                // A real application switch changes logical accessibility focus
                // even though the popup itself never gets native focus messages.
                if let Some(adapter) = self
                    .popups
                    .get_mut(target.id)
                    .and_then(|p| p.window_state.accessibility.as_mut())
                {
                    adapter.set_focus(*focused);
                }
            } else {
                accessibility.process_window_event(window.window.native(), &event);
            }
        }

        if let Err(error) = self.handle_window_event(event_loop, key, event) {
            self.handle_error(event_loop, error);
        }
    }

    #[cfg(winit_backend)]
    fn native_window(&self, id: WindowId) -> Option<&NativeWindow> {
        self.windows
            .key_for_native(id)
            .and_then(|key| self.windows.get(&key))
            .or_else(|| self.popups.get(id).map(|popup| &popup.window_state))
            .map(|state| state.window.native())
    }

    fn drag_target(&mut self, event_loop: &EventLoop, id: WindowId, event: DragEvent<'_>) {
        use crate::widgets::Event;

        let key = self.windows.key_for_native(id);
        let allowed = !self.native_modal.is_open()
            && !key.is_some_and(|key| self.blocked_dialog_target(key).is_some());
        let editing = allowed
            && match event {
                DragEvent::Text(drop) => drop.is_insertion(),
                DragEvent::File(drop) => drop.is_release(),
                DragEvent::Leave => false,
            };
        if allowed {
            let mut dispatch = |input| {
                if let Some(key) = key {
                    if content_dispatch::dispatch_window_event(&mut self.app, key, input) {
                        self.request_window_redraw(key);
                    }
                } else if let Some(popup) = self.popups.get_mut(id) {
                    let update = popup.popup.event(input);
                    if editing {
                        self.finish_popup_input_update(id, update);
                    } else {
                        self.apply_popup_update(id, update);
                    }
                }
            };
            match event {
                DragEvent::File(drop) => dispatch(Event::FileDrop(drop)),
                DragEvent::Text(drop) => {
                    dispatch(Event::TextDrop(drop));
                    if let Some(origin) = drop.moved_origin() {
                        dispatch(Event::TextMoved(origin));
                    }
                }
                DragEvent::Leave => {}
            }
            if editing && let Some(key) = key {
                self.sync_ime_allowed_for(key);
            }
        }
        let window = if let Some(key) = key {
            self.windows.get_mut(&key)
        } else {
            self.popups.get_mut(id).map(|p| &mut p.window_state)
        };
        let indicator = match event {
            DragEvent::Text(drop) if !drop.is_insertion() => drop
                .caret
                .get()
                .map(|rect| DropIndicator::Caret(rect, self.appearance.get().text_color())),
            DragEvent::File(drop) if !drop.is_release() => drop
                .target
                .get()
                .map(|rect| DropIndicator::File(rect, self.appearance.get().link_text_color())),
            _ => None,
        };
        if let Some(window) = window
            && window.drop_indicator != indicator
        {
            window.drop_indicator = indicator;
            window.request_redraw();
        }
        if editing && let Err(error) = self.sync_windows(event_loop) {
            self.handle_error(event_loop, error);
        }
    }

    fn wake(&mut self, event_loop: &EventLoop) {
        // Delivers pending native switch clicks first, so neither a
        // preference rebuild nor the accessibility actions below overtake them.
        self.refresh_preferences(false);

        for pending in self.accessibility_events.drain() {
            let key = match pending.target {
                AccessibilityTarget::Window(key) => key,
                AccessibilityTarget::Popup(opening) => {
                    self.handle_popup_accessibility_event(
                        pending.window_id,
                        &opening,
                        pending.event,
                    );
                    continue;
                }
            };

            // An editor can close and reopen with the same logical key while
            // a callback is queued. Never deliver the old window's action to
            // its replacement, whose node IDs may now describe other controls.
            if !self.windows.is_current(key, pending.window_id) {
                continue;
            }

            match pending.event {
                Request::Active(true) => {
                    if let Some(accessibility) = self
                        .windows
                        .get_mut(&key)
                        .and_then(|window| window.accessibility.as_mut())
                    {
                        accessibility.active = true;
                    }

                    self.sync_accessibility_for(key);
                }
                // Assistive technology acts for the user, so its actions
                // wait for a native modal like any other input. Queued ones
                // are dropped rather than replayed after the modal closed.
                Request::Action(_) if self.native_modal.is_open() => {}
                Request::Action(request) => {
                    let path = self
                        .windows
                        .get(&key)
                        .and_then(|window| window.accessibility.as_ref())
                        .and_then(|accessibility| {
                            accessibility.node_paths.get(&request.target_node).cloned()
                        });

                    if let Some(path) = &path {
                        self.finish_accessibility_composition(pending.window_id, request.action);
                        if content_dispatch::dispatch_accessibility_action(
                            &mut self.app,
                            key,
                            path,
                            &request,
                        ) {
                            self.request_window_redraw(key);
                        }
                    }

                    if let Err(error) = self.sync_windows(event_loop) {
                        self.handle_error(event_loop, error);
                        return;
                    }

                    self.apply_global_redraw_requests();
                    self.sync_accessibility_for(key);
                }
                Request::Active(false) => {
                    if let Some(accessibility) = self
                        .windows
                        .get_mut(&key)
                        .and_then(|window| window.accessibility.as_mut())
                    {
                        accessibility.active = false;
                        accessibility.node_paths.clear();
                    }
                }
            }
        }

        // Wakes carry no payload, and both backends coalesce them (winit 0.31
        // has no typed user events; Win32 keeps at most one wake message
        // queued). Results are published before the wake, so drain ready work
        // here before syncing windows/redraws, including while input is idle.
        // take_result is nonblocking; frame-only wakes simply find no result.
        self.finish_screen_pick();
        self.app.on_background_work();

        if let Err(error) = self.sync_windows(event_loop) {
            self.handle_error(event_loop, error);
            return;
        }

        self.apply_global_redraw_requests();

        if let Err(error) = self.process_due_updates(event_loop) {
            self.handle_error(event_loop, error);
            return;
        }

        self.sync_control_flow(event_loop, Instant::now());
    }

    fn key_binding(&mut self, _event_loop: &EventLoop, window_id: WindowId, action: &str) {
        self.record_key_binding(window_id, action);
    }
}
