//! Public GUI contracts and module selection for widgets, runtime and rendering.
//!
//! Native resources belong to their implementation modules; callers uphold each
//! public handle's UI-thread and ownership contract rather than accessing internals.

pub mod accessibility;
pub mod appearance;
pub mod host;
pub mod interaction;
mod runtime;
pub mod text;
// Test support for dependents' tests; see the `test-support` feature.
#[cfg(any(test, feature = "test-support"))]
pub use host::tasks::IdleRuntime;
pub use host::tasks::{BackgroundExecutor, BackgroundTask};
pub use interaction::click::ClickSettings;
pub use interaction::clipboard::{RichClipboard, TextClipboard};
#[cfg(all(target_os = "windows", any(test, feature = "test-support")))]
pub use platform::os::windows::present::gpu::with_test_gpu_canvas;
pub mod diagnostics;
pub use diagnostics::GuiResult;
pub use graphics::drawing;
pub use host::file_chooser;
pub use host::frame::FrameRequest;
#[doc(hidden)]
pub use host::scroll::Frame as ScrollFrame;
#[cfg(all(win32_backend, not(any(test, feature = "test-support"))))]
pub(crate) use platform::windowing::win32::tsf;
#[cfg(all(win32_backend, any(test, feature = "test-support")))]
pub use platform::windowing::win32::tsf;
pub mod graphics;
pub use graphics::icons;
pub use host::menu as menu_bar;
pub use interaction::events as input;
pub use text::markdown;
mod platform;
mod popup;
pub use widgets::overlays::protocol::result::{PopupResult, PopupValue};
mod presentation;
pub use appearance::theme;
pub use host::switch::{NativeSwitch, NativeSwitches};
pub use host::wake::WakeHandle;
pub use text::editor as text_input;
pub use text::editor::editing::Context as EditingContext;
pub use text::editor::native::NativeTextBodies;
pub mod widgets;
pub use host::window::{
    FullscreenMode, ResizeDirection, Window, WindowButtons, WindowDefinition, WindowIcon, WindowId,
    WindowKey, WindowLevel, WindowTheme,
};
pub use interaction::file_drop::FileDrop;
pub use interaction::text_drag::{
    Operation as TextDropOperation, TextDragImage, TextDragOrigin, TextDragSource, TextDrop,
};
#[cfg(target_os = "windows")]
#[doc(hidden)]
pub use platform::backend::desktop_test::run_with_hidden_window;
pub use platform::desktop::file_chooser::NativeModalHost;

pub use accessibility::{AccessibilityBuilder, AccessibilityTreeState};
pub use accesskit;
pub use interaction::events::ImeCursorArea;
pub use runtime::application::{
    Application, PendingQuit, QuitCompletion, QuitDecision, QuitReason, QuitResponse,
    WindowContent, WindowPresentation, defer_quit, dispatch_accessibility_action,
    dispatch_popup_result, dispatch_window_event, run_application,
};
// Re-exported so applications name sizes and positions through the GUI rather
// than depending on the exact `dpi` source the GUI and its backends share.
pub use dpi;
pub use graphics::text::FontContext;
pub use popup::{
    ColorEditor, ColorEditorHandle, PopupClose, PopupCommandProducer, PopupCommandQueue,
    PopupPanel, PopupQueueClosed, PopupSourceId, PopupStyles, PopupUpdate,
};

pub use interaction::bindings::{
    DialogKeyAction, command_modifier_active, context_menu_mouse_requested, dialog_key_action,
};
