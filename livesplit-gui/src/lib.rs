//! Public GUI contracts and module selection for widgets, runtime and rendering.
//!
//! Native resources belong to their implementation modules; callers uphold each
//! public handle's UI-thread and ownership contract rather than accessing internals.

pub mod accessibility;
pub mod appearance;
mod application;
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
pub use platform::windows::present::gpu::with_test_gpu_canvas;
pub mod diagnostics;
pub use graphics::drawing;
mod error;
pub use error::GuiResult;
pub use host::file_chooser;
pub use host::frame::FrameRequest;
#[doc(hidden)]
pub use scroll::Frame as ScrollFrame;
pub mod graphics;
pub use graphics::icons;
pub use host::menu as menu_bar;
pub use interaction::events as input;
pub use text::markdown;
mod platform;
mod popup_result;
mod popup_runtime;
pub use popup_result::{PopupResult, PopupValue};
mod presentation;
mod scroll;
mod switch;
pub use switch::{NativeSwitch, NativeSwitches};
pub use text::editor as text_input;
pub use text::editor::editing::Context as EditingContext;
pub use text::editor::native::NativeTextBodies;
pub mod theme;
pub use host::wake::WakeHandle;
pub mod widgets;
mod window;
#[cfg(target_os = "windows")]
#[doc(hidden)]
pub use platform::backend::desktop_test::run_with_hidden_window;
pub use window::{
    NativeModalHost, ResizeDirection, Window, WindowButtons, WindowDefinition, WindowIcon,
    WindowId, WindowKey, WindowLevel, WindowTheme,
};

pub use accessibility::{AccessibilityBuilder, AccessibilityTreeState};
pub use accesskit;
pub use application::{
    Application, PendingQuit, QuitCompletion, QuitDecision, QuitReason, QuitResponse,
    WindowContent, WindowPresentation, defer_quit, dispatch_accessibility_action,
    dispatch_popup_result, dispatch_window_event, run_application,
};
pub use interaction::events::ImeCursorArea;
// Re-exported so applications name sizes and positions through the GUI rather
// than depending on the exact `dpi` source the GUI and its backends share.
pub use dpi;
pub use graphics::text::FontContext;
pub use popup_runtime::{
    ColorEditor, ColorEditorHandle, PopupClose, PopupCommandProducer, PopupCommandQueue,
    PopupPanel, PopupQueueClosed, PopupSourceId, PopupStyles, PopupUpdate,
};

pub use platform::input::{
    DialogKeyAction, command_modifier_active, context_menu_mouse_requested, dialog_key_action,
};
