pub mod accessibility;
mod application;
mod background;
pub use background::{BackgroundExecutor, BackgroundTask};
mod drawing;
mod frame;
pub use frame::FrameRequest;
pub mod icons;
mod popup_runtime;
mod rendering;
pub mod text_input;
mod text_layout;
pub mod theme;
pub mod widgets;

pub use accessibility::{AccessibilityBuilder, AccessibilityTreeState};
pub use accesskit;
pub use application::{
    Application, GuiResult, ImeCursorArea, WindowDefinition, WindowKey, request_runtime_wake,
    run_application, shared_font_manager,
};
pub use popup_runtime::PopupSourceId;
pub use skia_safe;
pub use text_layout::shared_font_collection;
pub use winit;

pub fn command_modifier_active(modifiers: winit::keyboard::ModifiersState) -> bool {
    // Shortcut handling and additive-selection gestures should follow the
    // platform's primary command key instead of sprinkling ad hoc
    // Ctrl-or-Super checks throughout the codebase. macOS conventionally uses
    // Command for these interactions, while Windows and Linux use Control.
    // Centralizing that policy keeps the app's editing behavior consistent.
    #[cfg(target_os = "macos")]
    {
        modifiers.super_key()
    }

    #[cfg(not(target_os = "macos"))]
    {
        modifiers.control_key()
    }
}
