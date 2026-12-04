//! Application contracts, startup and the existing runner-owned storage.
//!
//! Runner implementation modules coordinate windows, popups and frames; lower
//! presentation resources belong to rendering and deadline workers to platform.
//! Native operations stay on the UI
//! thread. Storage and field order remain here to preserve ownership/drop order
//! and access from the existing desktop harness without exposing runner fields.
//! Startup supplies owned wake and font-resource dependencies before window callbacks.

pub(crate) mod windows;

mod accessibility_bridge;
mod content_dispatch;
mod frame_clock;
mod quit;
pub use crate::runtime::application::windows::content::{WindowContent, WindowPresentation};
use crate::runtime::application::windows::state::WindowState;
use crate::{
    FontContext, GuiResult, NativeModalHost, WindowDefinition, WindowId, WindowKey, WindowTheme,
    appearance::theme::{AppearanceHandle, CaretWidth, TextScale},
    host::{file_chooser::ModalState, menu as menu_bar, wake::WakeHandle},
    platform::{
        backend::{self, NativeWindow},
        controls::scroll_regions as scroll,
        desktop::{
            application::Session as NativeApplication, preferences::Monitor as PreferencesMonitor,
        },
        presentation::{
            pacing::{FrameWakeScheduler, start_frame_wake_scheduler},
            selected::RenderContext,
        },
        window::popup::PopupHandle,
    },
    popup::{PopupCommandQueue, PopupUpdate, PopupWindow},
    runtime::background::BackgroundRuntime,
    text::editor::{KillBuffer, TextInputContextMenuLabelsHandle},
    widgets::{Update, overlays::source::VisiblePopup},
};
use accessibility_bridge::AccessibilityEventQueue;
pub use content_dispatch::{
    dispatch_accessibility_action, dispatch_popup_result, dispatch_window_event,
};
use frame_clock::FrameClock;
pub use quit::{PendingQuit, QuitCompletion, QuitDecision, QuitReason, QuitResponse, defer_quit};
use std::{path::PathBuf, sync::Arc};
mod runner;

#[cfg(all(test, any(target_os = "windows", target_os = "linux")))]
pub(crate) mod tests;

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

    /// The application gained or lost foreground keyboard ownership.
    /// Focus transfers between this application's windows and popups leave
    /// activation unchanged. A background launch may never receive a gain.
    fn on_activation_changed(&mut self, _active: bool) {}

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
    /// `modal_host` runs native modals for it, such as file choosers; content
    /// may keep it, since it does not keep the window open.
    fn on_window_opened(&mut self, key: WindowKey, modal_host: NativeModalHost) -> GuiResult<()>;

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
    fn on_motion_changed(&mut self, _motion: crate::appearance::theme::Motion) {}

    /// Publish OS contrast colors without persisting them as the user's theme.
    fn on_contrast_changed(&mut self, _contrast: crate::appearance::theme::Contrast) {}

    /// Publish the OS text preference before building or refreshing UI geometry.
    fn on_text_scale_changed(&mut self, _scale: TextScale) {}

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
    // Owned in release order from here on, before anything can fail.
    let mut content = Content { app, popups };
    let custom_menu = NativeApplication::supports_menu_bar() && content.app.menu_bar().is_some();
    // One runtime per application, independent of rendering cadence. It must
    // outlive the event loop, so it lives in this scope rather than the runner.
    let background = BackgroundRuntime::new()?;
    // Portable startup has no scheduler worker, so keep the returned wake guard
    // alive for the whole event loop. On Windows the worker owns the wake instead.
    let mut _retained_scheduler_wake = None;

    backend::run(custom_menu, |startup| {
        // Taking `content` whole makes the closure capture it whole: with
        // disjoint field captures, a closure the backend drops without
        // calling (its event loop failed to start) would release the fields
        // in an unspecified order. Moved out here, the locals keep the order
        // for failures before the runner exists: content is released before
        // the consumer.
        let content = content;
        let popup_commands = content.popups;
        let mut app = content.app;
        // Bind each service to this loop so late notifications cannot be
        // redirected to another application instance.
        let wake = startup.wake;
        // Installed after the backend created the native application, before
        // its event loop starts: startup file deliveries can then wait in the
        // instance-owned mailbox.
        let mut native_application = NativeApplication::new(wake.clone())?;

        if custom_menu {
            native_application.sync_menu(app.menu_bar());
        }

        let executor = background.executor(wake.clone());
        app.on_background_ready(executor.clone());
        app.on_wake_ready(wake.clone());

        let context =
            RenderContext::new(startup.display, app.hardware_acceleration(), wake.clone());

        let preferences =
            PreferencesMonitor::observing(wake.clone(), background.executor(wake.clone()));

        let (frame_wake_scheduler, scheduler_wake) = start_frame_wake_scheduler(wake);
        _retained_scheduler_wake = scheduler_wake;

        Runner::new(
            context,
            app,
            frame_wake_scheduler,
            text_input_menu_labels,
            appearance,
            popup_commands,
            native_application,
            preferences,
            executor,
        )
    })
}

/// Application content and the consumer of the popup commands it publishes,
/// held together until the runner takes them.
///
/// Content may publish popup closes while it is dropped, which fails once the
/// consumer is gone, so content must be released first on every path,
/// including startup failures before the runner exists. Fields drop in
/// declaration order; function parameters drop in reverse order (the queue,
/// passed last, would go first) and a closure's captures in an unspecified
/// one.
struct Content<A> {
    app: A,
    popups: PopupCommandQueue,
}

struct Runner<A> {
    // Native kill/yank follows the application session, including popup fields.
    // Controllers retain only this text buffer, never its source field/window.
    kill_buffer: KillBuffer,
    // Native focus notifications, not per-frame OS queries, select menu context.
    focused_window: Option<WindowId>,
    // Whether a native modal, such as a file chooser, is open. Shared with
    // every window's modal host; while it is set, no window receives input.
    native_modal: ModalState,
    context: RenderContext,
    accessibility_events: Arc<AccessibilityEventQueue>,
    frame_clock: FrameClock,
    preferences: PreferencesMonitor,
    // Shared by every window's scroll host: one wheel gesture can span
    // windows when the pointer crosses between them.
    scroll_input: scroll::Input,
    native_application: NativeApplication,
    native_quit: runner::app_lifecycle::QuitFlow,
    executor: crate::BackgroundExecutor,
    screen_pick: Option<runner::popups::ScreenPick>,
    app: A,
    windows: crate::runtime::application::windows::registry::WindowRegistry<WindowKey, WindowState>,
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
    _visible: Option<VisiblePopup>,
    popup: PopupWindow,
    // Borrowed native tokens are valid only while the retained lifetime below
    // keeps the window and its ancestors alive. Record them once at open.
    native_handle: Option<PopupHandle>,
    owner_for_children: Option<PopupHandle>,
    has_material: bool,
    window_state: WindowState,
    // Keep the entire native ancestry alive until this popup's presenter and
    // own window references have been released, including failed construction.
    lifetime: crate::runtime::application::windows::lifetime::WindowLifetime<NativeWindow>,
}

impl PopupState {
    fn id(&self) -> WindowId {
        self.window_state.id()
    }
}

#[cfg(test)]
mod content_tests {
    use crate::{
        PopupCommandProducer, PopupCommandQueue, PopupSourceId, runtime::application::Content,
    };
    use std::{cell::Cell, rc::Rc};

    /// Content that closes its popup when dropped, as widgets owning popups do.
    struct ClosesOnDrop {
        producer: PopupCommandProducer,
        closed: Rc<Cell<Option<bool>>>,
    }

    impl Drop for ClosesOnDrop {
        fn drop(&mut self) {
            let published = self
                .producer
                .request_popup_close(&PopupSourceId::new())
                .is_ok();
            self.closed.set(Some(published));
        }
    }

    #[test]
    fn content_is_released_before_its_popup_consumer_when_startup_fails() {
        let popups = PopupCommandQueue::new();
        let closed = Rc::new(Cell::new(None));
        let app = ClosesOnDrop {
            producer: popups.producer(),
            closed: closed.clone(),
        };

        // What a failed startup drops, whether before the event loop or with
        // the setup closure the backend never called.
        let content = Content { app, popups };
        let never_called = move || {
            let _content = content;
        };
        drop(never_called);

        assert_eq!(closed.get(), Some(true));
    }
}
