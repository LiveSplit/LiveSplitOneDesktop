//! Popup commands, content implementations and existing native-window policy.
//!
//! Widgets enqueue requests; the application runner owns native windows, drains
//! commands and resolves focus/teardown. Native chrome, placement and initial-focus
//! classification delegate to platform/popup. Hierarchy transitions and content
//! dispatch remain here; content must not interpret native handles itself.
//! Runtime entry points are re-exported here so callers retain their current paths.

mod color_picker;
mod commands;
mod content;
mod drawing;
mod dropdown;
mod focus;
mod material;
mod menu;
mod panel;
pub(crate) mod text_input_context_menu;
mod tooltip;
mod window;

pub use crate::widgets::overlays::protocol::update::{PopupClose, PopupUpdate};
pub use crate::widgets::overlays::requests::PopupQueueClosed;
pub use crate::widgets::overlays::source::PopupSourceId;
pub(crate) use color_picker::ColorPickerPopup;
pub use color_picker::{ColorEditor, ColorEditorHandle};
pub(crate) use commands::PopupCommand;
pub use commands::{PopupCommandProducer, PopupCommandQueue};
pub(crate) use content::{PopupAccessibilityInputs, PopupContent, PopupPaintInputs};
pub(crate) use focus::OwnerInput;
pub use panel::{ActionButton, PopupPanel, PopupStyles};
pub(crate) use window::PopupWindow;
