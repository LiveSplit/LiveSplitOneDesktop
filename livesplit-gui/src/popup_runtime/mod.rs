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
mod geometry;
mod material;
mod menu;
mod panel;
mod panel_styles;
mod source;
pub(crate) mod text_input_context_menu;
mod tooltip;
mod update;
mod window;

pub(crate) use color_picker::ColorPickerPopup;
pub use color_picker::{ColorEditor, ColorEditorHandle};
pub(crate) use commands::PopupCommand;
pub use commands::{PopupCommandProducer, PopupCommandQueue, PopupQueueClosed};
pub(crate) use content::{PopupAccessibilityInputs, PopupContent, PopupPaintInputs};
pub(crate) use dropdown::SuggestionRequest;
pub(crate) use geometry::RectAnchor;
pub(crate) use menu::menu_height_limit;
pub use panel::PopupPanel;
pub use panel_styles::PopupStyles;
pub(crate) use source::AnchoredPopup;
pub use source::PopupSourceId;
pub use update::{PopupClose, PopupUpdate};
pub(crate) use window::PopupWindow;
