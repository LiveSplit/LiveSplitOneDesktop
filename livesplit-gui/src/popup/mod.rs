//! Popup commands, content implementations and existing native-window policy.
//!
//! Widgets enqueue requests; the application runner owns native windows, drains
//! commands and resolves focus/teardown. Native chrome, placement and initial-focus
//! classification delegate to platform/popup. Hierarchy transitions and content
//! dispatch remain here; content must not interpret native handles itself.
//! Runtime entry points are re-exported here so callers retain their current paths.

mod commands;
mod content;
mod drawing;
mod focus;
mod widget_constructors;
mod window;

pub(crate) use crate::popup::content::color_picker::ColorPickerPopup;
pub use crate::popup::content::color_picker::{ColorEditor, ColorEditorHandle};
pub use crate::popup::content::panel::{ActionButton, PopupPanel, PopupStyles};
pub use crate::widgets::overlays::protocol::update::{PopupClose, PopupUpdate};
pub use crate::widgets::overlays::requests::PopupQueueClosed;
pub use crate::widgets::overlays::source::PopupSourceId;
pub(crate) use commands::PopupCommand;
pub use commands::{PopupCommandProducer, PopupCommandQueue};
pub(crate) use content::{PopupAccessibilityInputs, PopupContent, PopupPaintInputs};
pub(crate) use drawing::material::PopupChrome;
pub(crate) use focus::OwnerInput;
pub(crate) use window::PopupWindow;
