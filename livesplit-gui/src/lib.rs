//! Public GUI contracts and module selection for widgets, runtime and rendering.
//!
//! Native resources belong to their implementation modules; callers uphold each
//! public handle's UI-thread and ownership contract rather than accessing internals.

pub mod accessibility;
mod application;
mod background;
// Test support for dependents' tests; see the `test-support` feature.
#[cfg(any(test, feature = "test-support"))]
pub use background::IdleRuntime;
pub use background::{BackgroundExecutor, BackgroundTask};
#[cfg(all(target_os = "windows", any(test, feature = "test-support")))]
pub use platform::windows::present::gpu::with_test_gpu_canvas;
mod click;
mod clipboard;
pub use clipboard::{RichClipboard, TextClipboard};
mod color_model;
pub use click::ClickSettings;
pub mod diagnostics;
pub mod drawing;
mod error;
pub mod file_chooser;
pub use error::GuiResult;
mod frame;
pub use frame::FrameRequest;
#[doc(hidden)]
pub use scroll::Frame as ScrollFrame;
pub mod graphics;
mod icon_model;
pub mod icons;
pub mod input;
mod list_navigation;
pub mod markdown;
pub mod menu_bar;
mod platform;
mod pointer_selection;
mod popup_result;
mod popup_runtime;
pub use popup_result::{PopupResult, PopupValue};
mod presentation;
mod render_primitives;
mod rendering;
mod scroll;
mod style_model;
mod switch;
pub use switch::{NativeSwitch, NativeSwitches};
pub use text_input::native::NativeTextBodies;
pub mod text_input;
pub use text_input::editing::Context as EditingContext;
pub mod theme;
mod wake;
pub use wake::WakeHandle;
pub mod widgets;
mod window;
mod words;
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
    Application, ImeCursorArea, PendingQuit, QuitCompletion, QuitDecision, QuitReason,
    QuitResponse, WindowContent, WindowPresentation, defer_quit, dispatch_accessibility_action,
    dispatch_popup_result, dispatch_window_event, run_application,
};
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
