//! Application contracts, startup and the existing runner-owned storage.
//!
//! Runner implementation modules coordinate windows, popups and frames; lower
//! presentation resources belong to rendering and deadline workers to platform.
//! Native operations stay on the UI
//! thread. Storage and field order remain here to preserve ownership/drop order
//! and access from the existing desktop harness without exposing runner fields.
//! Startup supplies owned wake and font-resource dependencies before window callbacks.

mod accessibility_bridge;
mod content_dispatch;
mod frame_clock;
mod quit;
mod window_content;
use crate::{
    FontContext, GuiResult, WindowButtons, WindowIcon, WindowId, WindowLevel, WindowTheme,
    background::BackgroundRuntime,
    graphics::{Point, text::TextAntialiasing},
    input::ImeHint,
    menu_bar,
    platform::{
        application::Session as NativeApplication,
        pacing::{FrameWakeScheduler, start_frame_wake_scheduler},
        preferences::Monitor as PreferencesMonitor,
        scroll,
    },
    popup_runtime::{PopupCommandQueue, PopupUpdate, PopupWindow},
    rendering::RenderContext,
    text_input::{KillBuffer, TextInputContextMenuLabelsHandle},
    theme::{AppearanceHandle, CaretWidth},
    wake::WakeHandle,
    widgets::Update,
};
use accessibility_bridge::AccessibilityEventQueue;
pub use content_dispatch::{
    dispatch_accessibility_action, dispatch_popup_result, dispatch_window_event,
};
use dpi::Size;
use frame_clock::FrameClock;
pub use quit::{PendingQuit, QuitCompletion, QuitDecision, QuitReason, QuitResponse, defer_quit};
use std::{path::PathBuf, sync::Arc};
pub use window_content::{WindowContent, WindowPresentation};
use window_state::WindowState;
use winit::{
    event_loop::{ControlFlow, EventLoop},
    // The runner still holds winit's own windows; the alias keeps them apart
    // from the handle content receives.
    window::Window as NativeWindow,
};
mod runner;
mod window_lifetime;
mod window_registry;
mod window_state;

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

/// How an application wants one of its windows to look and behave. The
/// runner creates the native window from this and keeps it in sync with the
/// title, theme and level of later definitions; the remaining fields apply
/// only when the window is created.
pub struct WindowDefinition {
    pub key: WindowKey,
    /// The title bar and task switcher text.
    pub title: String,
    /// The drawable area's initial size. None lets the platform choose.
    pub surface_size: Option<Size>,
    /// The smallest drawable area the user may resize the window to.
    pub min_surface_size: Option<Size>,
    pub resizable: bool,
    /// Whether the platform draws a title bar and frame. Without them, content
    /// draws its own chrome and starts moves and resizes through [`crate::Window`].
    pub decorations: bool,
    pub buttons: WindowButtons,
    pub icon: Option<WindowIcon>,
    /// Request per-pixel alpha on supported backends when creating the window.
    /// The backend decides how: Windows presentation manages its own
    /// composition styles rather than the native window's transparency hint.
    pub transparent: bool,
    /// The window's text antialiasing preference (subpixel by default, where
    /// the backend and an opaque surface allow it).
    pub text_antialiasing: TextAntialiasing,
    pub theme: Option<WindowTheme>,
    pub window_level: WindowLevel,
    pub owner: Option<WindowKey>,
    pub modal: bool,
    pub show_in_taskbar: bool,
}

impl WindowDefinition {
    /// A resizable, decorated window with every title bar button, no icon
    /// and a platform-chosen size.
    pub fn new(key: WindowKey, title: impl Into<String>) -> Self {
        Self {
            key,
            title: title.into(),
            surface_size: None,
            min_surface_size: None,
            resizable: true,
            decorations: true,
            buttons: WindowButtons::default(),
            icon: None,
            transparent: false,
            text_antialiasing: TextAntialiasing::Subpixel,
            theme: None,
            window_level: WindowLevel::Normal,
            owner: None,
            modal: false,
            show_in_taskbar: true,
        }
    }

    pub fn surface_size(mut self, size: impl Into<Size>) -> Self {
        self.surface_size = Some(size.into());
        self
    }

    pub fn min_surface_size(mut self, size: impl Into<Size>) -> Self {
        self.min_surface_size = Some(size.into());
        self
    }

    pub const fn resizable(mut self, resizable: bool) -> Self {
        self.resizable = resizable;
        self
    }

    pub const fn decorations(mut self, decorations: bool) -> Self {
        self.decorations = decorations;
        self
    }

    pub fn icon(mut self, icon: Option<WindowIcon>) -> Self {
        self.icon = icon;
        self
    }

    pub const fn transparent(mut self, transparent: bool) -> Self {
        self.transparent = transparent;
        self
    }

    pub const fn text_antialiasing(mut self, text_antialiasing: TextAntialiasing) -> Self {
        self.text_antialiasing = text_antialiasing;
        self
    }

    pub const fn theme(mut self, theme: Option<WindowTheme>) -> Self {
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
        self.buttons = WindowButtons::CLOSE;
        self
    }
}

/// Owns application-wide services, logical lifecycle decisions and command effects.
/// Content selectors lend existing state without allocation. Results are applied
/// only after the returned content borrow ends, including on popup/a11y paths.
pub trait Application {
    /// Application-owned command envelope, consumed after a content borrow ends.
    type Command;
    /// A borrowed adapter value, allowing typed windows without heap allocation.
    type Content<'a>: WindowContent<Command = Self::Command>
    where
        Self: 'a;

    /// Lend read-only queries for a live logical key; return None after closure.
    fn content(&self, key: WindowKey) -> Option<&dyn WindowPresentation>;

    /// Lend mutable content. Do not retain it while applying command effects.
    fn content_mut(&mut self, key: WindowKey) -> Option<Self::Content<'_>>;

    /// Apply owned effects and return whether the originating window needs a
    /// redraw. Wider changes use the application's global redraw publication.
    fn apply_window_update(&mut self, update: Update<Self::Command>) -> bool;

    /// Receives an explicit executor once, before windows are opened. The
    /// runner owns its lifetime; windows may keep cheap cloned handles.
    fn on_background_ready(&mut self, _executor: crate::BackgroundExecutor) {}

    /// Receives this runtime's wake target once, after background initialization
    /// and before any windows open. Bind already-created command queues here and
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

    /// Whether background timing work must remain responsive while occluded.
    /// Supporting backends sample this at existing reconciliation boundaries;
    /// it must not allocate, poll the OS or request frames. This is independent
    /// of visible animation, since a timer may use a completely static layout.
    fn requires_background_activity(&self) -> bool {
        false
    }

    fn windows(&self) -> Vec<WindowDefinition>;

    fn take_global_redraw_request(&mut self) -> bool;

    /// The native window for `key` now exists; its first frame follows.
    fn on_window_opened(&mut self, key: WindowKey) -> GuiResult<()>;

    fn on_window_close_requested(&mut self, key: WindowKey) -> bool;

    /// Request application-wide termination through the application's normal
    /// confirmation workflow. Window-close handlers decide which logical window
    /// represents the application and delegate here; auxiliary closes stay local.
    /// Deferred observers are checked after application callbacks, never by
    /// continuously requesting frames. Native termination integration belongs to
    /// the backend and must honor cancellation as well as delayed permission.
    fn on_quit_requested(&mut self, _reason: QuitReason) -> QuitResponse {
        QuitResponse::Allowed
    }

    /// Accept an owned batch of external file paths on the UI thread. The
    /// application chooses formats, validates files and confirms replacements;
    /// native callbacks enqueue delivery instead of reentering borrowed content.
    fn on_open_files(&mut self, _paths: Vec<PathBuf>) {}

    /// Select existing logical content to show for a native reopen request.
    /// Return `None` while exiting or when there is nothing to reopen. The
    /// backend owns activation/restore policy and honors native modal blockers.
    fn on_reopen(&mut self) -> Option<WindowKey> {
        None
    }

    /// Advance deferred lifecycle requests after content dispatch and before
    /// enumerating desired windows. Use existing callback boundaries; queued
    /// lifecycle work must not introduce periodic wakes or idle frame requests.
    fn on_lifecycle_work(&mut self) {}

    /// Lend a cached native menu publication. Called only on supporting
    /// backends, before startup and at ordinary UI boundaries. An unchanged
    /// publication must avoid allocations and retain its revision.
    fn menu_bar(&mut self) -> Option<&menu_bar::Definition> {
        None
    }

    /// Deliver outside native/content borrows. Reject stale identities and
    /// revalidate availability against current application state before acting.
    fn on_menu_command(&mut self, _command: menu_bar::Command) {}

    fn on_window_closed(&mut self, key: WindowKey);

    fn on_system_theme_changed(&mut self, theme: Option<WindowTheme>);

    /// Publish the cached OS motion preference before constructing controls or
    /// refreshing existing ones. This callback never asks the OS for settings.
    fn on_motion_changed(&mut self, _motion: crate::theme::Motion) {}

    /// Publish OS contrast colors without persisting them as the user's theme.
    fn on_contrast_changed(&mut self, _contrast: crate::theme::Contrast) {}

    /// Publish cached logical caret thickness before constructing or refreshing
    /// controls. Native queries belong to the platform preference monitor.
    fn on_caret_width_changed(&mut self, _width: CaretWidth) {}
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
    let mut builder = EventLoop::builder();
    let custom_menu = NativeApplication::supports_menu_bar() && app.menu_bar().is_some();
    NativeApplication::configure_event_loop(&mut builder, custom_menu);
    let event_loop = builder.build()?;
    event_loop.set_control_flow(ControlFlow::Wait);

    let event_loop_proxy = event_loop.create_proxy();
    // One runtime per application, independent of rendering cadence.
    let background = BackgroundRuntime::new()?;
    // Bind each service to this loop so late notifications cannot be redirected
    // to another application instance. The handle owns the originating proxy.
    let wake = WakeHandle::new(event_loop_proxy);
    // Install after winit creates NSApplication, before entering its event loop.
    // Startup file deliveries can then wait in the instance-owned mailbox.
    let mut native_application = NativeApplication::new(wake.clone())?;

    if custom_menu {
        native_application.sync_menu(app.menu_bar());
    }

    app.on_background_ready(background.executor(wake.clone()));
    app.on_wake_ready(wake.clone());

    let context = RenderContext::new(
        event_loop.owned_display_handle(),
        app.hardware_acceleration(),
        wake.clone(),
    );

    let mut preferences = PreferencesMonitor::new(wake.clone());
    preferences.start(background.executor(wake.clone()));

    // Portable startup has no scheduler worker, so keep the returned wake guard
    // alive for this whole scope. On Windows the worker owns the wake instead.
    let (frame_wake_scheduler, _retained_scheduler_wake) = start_frame_wake_scheduler(wake);

    let runner = Runner::new(
        context,
        app,
        frame_wake_scheduler,
        text_input_menu_labels,
        appearance,
        popup_commands,
        native_application,
        preferences,
    )?;

    event_loop.run_app(runner)?;

    Ok(())
}

struct Runner<A> {
    // Native kill/yank follows the application session, including popup fields.
    // Controllers retain only this text buffer, never its source field/window.
    kill_buffer: KillBuffer,
    // Native focus notifications, not per-frame OS queries, select menu context.
    focused_window: Option<WindowId>,
    context: RenderContext,
    accessibility_events: Arc<AccessibilityEventQueue>,
    frame_clock: FrameClock,
    preferences: PreferencesMonitor,
    // Shared by every window's scroll host: one wheel gesture can span
    // windows when the pointer crosses between them.
    scroll_input: scroll::Input,
    native_application: NativeApplication,
    native_quit: runner::native_lifecycle::QuitFlow,
    app: A,
    windows: window_registry::WindowRegistry<WindowKey, WindowState>,
    popups: runner::PopupHierarchy<PopupState, PopupUpdate>,
    fonts: FontContext,
    text_input_menu_labels: TextInputContextMenuLabelsHandle,
    appearance: AppearanceHandle,
    // Keep pending storage alive through application, native-window and popup
    // teardown. Producers are weak and cannot form a content/consumer cycle.
    popup_commands: PopupCommandQueue,
}

// The runner coordinates explicit owners for native storage, popup hierarchy,
// presentation, accessibility delivery and frame timing. Native creation and
// application callback sequencing stay at this event-loop boundary rather than
// being hidden behind a general-purpose runtime service/context.

struct PopupState {
    popup: PopupWindow,
    window_state: WindowState,
    // Keep the entire native ancestry alive until this popup's presenter and
    // own window references have been released, including failed construction.
    lifetime: window_lifetime::WindowLifetime<dyn NativeWindow>,
}

impl PopupState {
    fn id(&self) -> WindowId {
        self.window_state.id()
    }
}
