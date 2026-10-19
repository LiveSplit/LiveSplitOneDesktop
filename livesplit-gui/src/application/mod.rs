//! Application contracts, startup and the existing runner-owned storage.
//!
//! Runner implementation modules coordinate windows, popups and frames; lower
//! presentation resources belong to rendering and deadline workers to platform.
//! Native operations stay on the UI
//! thread. Storage and field order remain here to preserve ownership/drop order
//! and access from the existing desktop harness without exposing runner fields.
//! Startup supplies owned wake and font-resource dependencies before window callbacks.

mod accessibility_bridge;
mod runner;
mod window_state;

use crate::FontContext;
use accesskit::ActionRequest;
use skia_safe::{Canvas, Point};
use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};
use winit::{
    cursor::CursorIcon,
    dpi::LogicalSize,
    event::{ElementState, Ime, KeyEvent, MouseButton, MouseScrollDelta},
    event_loop::{ControlFlow, EventLoop},
    keyboard::ModifiersState,
    window::{ImeHint, Theme, Window, WindowAttributes, WindowButtons, WindowId, WindowLevel},
};

use crate::{
    AccessibilityTreeState, FrameRequest, GuiResult,
    platform::pacing::{FrameWakeScheduler, start_frame_wake_scheduler},
    popup_runtime::{PopupCommandQueue, PopupUpdate, PopupWindow},
    rendering::RenderContext,
    text_input::TextInputContextMenuLabelsHandle,
    theme::AppearanceHandle,
    wake::WakeHandle,
};
use accessibility_bridge::AccessibilityEventQueue;
use window_state::WindowState;

// A synthetic clock is only a fallback for platforms without native pacing or
// while the Windows compositor clock is unavailable. Both GPU and native
// software presentation otherwise follow display/compositor readiness.
const SOFTWARE_FRAME_INTERVAL: Duration = Duration::from_nanos(1_000_000_000 / 60);

#[cfg(all(test, target_os = "windows"))]
pub(crate) mod tests;

#[derive(Clone, Copy)]
pub struct ImeCursorArea {
    pub position: Point,
    pub size: (f32, f32),
    /// Content hints accompany the focused caret so containers preserve the
    /// input's privacy policy when forwarding or translating its cursor area.
    /// The runtime sends only these hints and geometry, never surrounding text.
    pub hint: ImeHint,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct WindowKey(u64);

impl WindowKey {
    pub const fn new(value: u64) -> Self {
        Self(value)
    }

    pub const fn raw(self) -> u64 {
        self.0
    }
}

pub struct WindowDefinition {
    pub key: WindowKey,
    pub attributes: WindowAttributes,
    /// Request per-pixel alpha on supported backends when creating the window.
    /// This is separate from native attributes because Windows presentation
    /// manages its own composition styles rather than winit's transparency hint.
    pub transparent: bool,
    pub theme: Option<Theme>,
    pub window_level: WindowLevel,
    pub owner: Option<WindowKey>,
    pub modal: bool,
    pub show_in_taskbar: bool,
}

impl WindowDefinition {
    pub fn new(key: WindowKey, attributes: WindowAttributes) -> Self {
        Self {
            key,
            attributes,
            transparent: false,
            theme: None,
            window_level: WindowLevel::Normal,
            owner: None,
            modal: false,
            show_in_taskbar: true,
        }
    }

    pub const fn transparent(mut self, transparent: bool) -> Self {
        self.transparent = transparent;
        self
    }

    pub const fn theme(mut self, theme: Option<Theme>) -> Self {
        self.theme = theme;
        self
    }

    pub const fn window_level(mut self, window_level: WindowLevel) -> Self {
        self.window_level = window_level;
        self
    }

    pub const fn owner(mut self, owner: WindowKey) -> Self {
        self.owner = Some(owner);
        self
    }

    pub const fn modal(mut self, modal: bool) -> Self {
        self.modal = modal;
        self
    }

    pub const fn show_in_taskbar(mut self, show_in_taskbar: bool) -> Self {
        self.show_in_taskbar = show_in_taskbar;
        self
    }

    pub fn dialog(mut self, owner: WindowKey) -> Self {
        self.owner = Some(owner);
        self.modal = true;
        self.show_in_taskbar = false;
        // Modal dialogs are transient task-focused surfaces that should not
        // become independent top-level windows in the window manager. Allowing
        // maximize/minimize on modal children leads to surprising UX (for
        // example: minimizing the dialog while the owner stays blocked, or
        // maximizing tiny confirmation prompts into mostly empty windows).
        // We normalize this here so every caller of `.dialog(...)` gets
        // consistent behavior without duplicating platform-window attributes
        // in each individual dialog implementation.
        self.attributes = self.attributes.with_enabled_buttons(WindowButtons::CLOSE);
        self
    }
}

pub trait Application {
    /// Receives an explicit executor once, before windows are opened. The
    /// runner owns its lifetime; windows may keep cheap cloned handles.
    fn on_background_ready(&mut self, _executor: crate::BackgroundExecutor) {}

    /// Receives this runtime's wake target once, after background initialization
    /// and before any windows open. Bind pre-existing command queues here and
    /// notify pending work after releasing their locks. Clones are thread-safe
    /// and remain attached to this loop for late worker notifications.
    fn on_wake_ready(&mut self, _wake: WakeHandle) {}

    /// Receives this runtime's font context once, after default-typeface validation
    /// and paragraph-font initialization, before any windows open or are laid out.
    /// Retained clones support UI-thread work outside paint callbacks, such as font
    /// selection and sizing probes. Keep this context for the runtime's lifetime.
    fn on_fonts_ready(&mut self, _fonts: &FontContext) {}

    /// Called on the UI thread after background results have been published.
    /// Drain completed tasks here and request redraws for changed UI state.
    fn on_background_work(&mut self) {}

    /// Startup preference, sampled once before any renderer or HWND is created.
    /// Enabling acceleration permits software recovery if the GPU fails. A
    /// disabled preference skips GPU initialization entirely, avoiding its RAM
    /// cost; changing the saved preference requires restarting the application.
    /// Platforms without a GPU backend always use software regardless of this.
    fn hardware_acceleration(&self) -> bool {
        true
    }

    fn windows(&self) -> Vec<WindowDefinition>;

    fn take_global_redraw_request(&mut self) -> bool;

    fn on_window_popup_state_changed(&mut self, _key: WindowKey) -> bool {
        false
    }

    fn on_window_opened(&mut self, key: WindowKey, window: &dyn Window) -> GuiResult<()>;

    fn on_window_close_requested(&mut self, key: WindowKey) -> bool;

    fn on_window_closed(&mut self, key: WindowKey);

    fn on_window_focused(&mut self, key: WindowKey, focused: bool) -> bool;

    fn on_system_theme_changed(&mut self, theme: Option<Theme>);

    fn on_window_modifiers_changed(&mut self, key: WindowKey, modifiers: ModifiersState);

    fn on_window_cursor_moved(
        &mut self,
        key: WindowKey,
        window: &dyn Window,
        position: Point,
    ) -> bool;

    fn on_window_cursor_left(&mut self, key: WindowKey) -> bool;

    fn on_window_frame(&mut self, key: WindowKey, window: &dyn Window, now: Instant) -> bool;

    fn window_frame_request(&self, key: WindowKey) -> FrameRequest;

    fn on_window_mouse_input(
        &mut self,
        key: WindowKey,
        window: &dyn Window,
        position: Option<Point>,
        state: ElementState,
        button: MouseButton,
    ) -> bool;

    fn on_window_mouse_wheel(&mut self, key: WindowKey, delta: &MouseScrollDelta) -> bool;

    fn on_window_keyboard_input(&mut self, key: WindowKey, event: &KeyEvent) -> bool;

    fn on_window_ime(&mut self, key: WindowKey, event: Ime) -> bool;

    fn on_window_resized(
        &mut self,
        key: WindowKey,
        size: LogicalSize<f64>,
        scale_factor: f64,
    ) -> GuiResult<()>;

    fn on_window_scale_factor_changed(
        &mut self,
        key: WindowKey,
        size: LogicalSize<f64>,
        scale_factor: f64,
    ) -> GuiResult<()>;

    fn render_window(
        &mut self,
        key: WindowKey,
        canvas: &Canvas,
        fonts: &FontContext,
        width: f32,
        height: f32,
        render_state: crate::widgets::RenderState,
    ) -> GuiResult<Option<LogicalSize<f64>>>;

    fn ime_allowed(&self, key: WindowKey) -> bool;

    fn ime_cursor_area(&self, key: WindowKey) -> Option<ImeCursorArea>;

    fn cursor_icon(&self, key: WindowKey) -> CursorIcon;

    fn accessibility_tree(
        &mut self,
        key: WindowKey,
        window: &dyn Window,
        fonts: &FontContext,
        width: f32,
        height: f32,
    ) -> Option<AccessibilityTreeState>;

    fn on_accessibility_action(
        &mut self,
        key: WindowKey,
        path: &[usize],
        request: ActionRequest,
    ) -> bool;
}

/// Run an application with its caller-owned UI-thread menu labels and appearance.
/// Publish changes before requesting UI refreshes. Open and future menu paint
/// paths read this application's inputs; the runtime has no preference authority.
/// Create the popup consumer before the application and pass its producer to all
/// popup-capable content. Startup requests are retained until the existing drains.
pub fn run_application<A: Application + 'static>(
    app: A,
    text_input_menu_labels: TextInputContextMenuLabelsHandle,
    appearance: AppearanceHandle,
    popups: PopupCommandQueue,
) -> GuiResult<()> {
    // Local drop order also protects startup failures before Runner exists:
    // application-owned producers/content are released before the consumer.
    let popup_commands = popups;
    let mut app = app;
    let event_loop = EventLoop::builder().build()?;
    event_loop.set_control_flow(ControlFlow::Wait);

    let event_loop_proxy = event_loop.create_proxy();
    // One runtime per application, independent of rendering cadence.
    let background = crate::background::BackgroundRuntime::new()?;
    // Bind each service to this loop so late notifications cannot be redirected
    // to another application instance. The handle owns the originating proxy.
    let wake = WakeHandle::new(event_loop_proxy);
    app.on_background_ready(background.executor(wake.clone()));
    app.on_wake_ready(wake.clone());
    let context = RenderContext::new(
        event_loop.owned_display_handle(),
        app.hardware_acceleration(),
        wake.clone(),
    );

    // Portable startup previously kept its unused local wake through return.
    // Retain the returned guard in this scope; Windows owns the wake in its worker.
    let (frame_wake_scheduler, _retained_scheduler_wake) = start_frame_wake_scheduler(wake);

    let runner = Runner::new(
        context,
        app,
        frame_wake_scheduler,
        text_input_menu_labels,
        appearance,
        popup_commands,
    )?;

    event_loop.run_app(runner)?;

    Ok(())
}

struct Runner<A> {
    context: RenderContext,
    accessibility_events: Arc<AccessibilityEventQueue>,
    frame_wake_scheduler: FrameWakeScheduler,
    app: A,
    windows: HashMap<WindowKey, WindowState>,
    window_ids: HashMap<WindowId, WindowKey>,
    popups: Vec<PopupState>,
    // Focus can legitimately bounce around within a popup hierarchy while it stays
    // open, especially when moving between parent menus and submenus. We therefore
    // defer popup close requests that come from blur/focus-loss style signals and
    // only apply them after the hierarchy has had a chance to settle.
    pending_popup_focus_updates: Vec<(WindowId, PopupUpdate)>,
    fonts: FontContext,
    text_input_menu_labels: TextInputContextMenuLabelsHandle,
    appearance: AppearanceHandle,
    // Keep pending storage alive through application, native-window and popup
    // teardown. Producers are weak and cannot form a content/consumer cycle.
    popup_commands: PopupCommandQueue,
}

// FIXME: `Runner` currently owns window creation/destruction, modal ownership,
// popup hierarchy rules, accessibility adapters, rendering surfaces, platform
// window attributes, and frame scheduling. That makes changes in one subsystem
// risky because every concern shares the same event-handling loop. Split this
// into focused services (window registry, popup manager, presenter, accessibility
// bridge, frame clock) and let this type coordinate them rather than implement
// all of them directly.

struct PopupState {
    popup: PopupWindow,
    window_state: WindowState,
}

impl PopupState {
    fn id(&self) -> WindowId {
        self.window_state.id()
    }
}
