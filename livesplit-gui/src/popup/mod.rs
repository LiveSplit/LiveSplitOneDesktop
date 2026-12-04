//! Typed popup command consumption, content, painting and dismissal policy.
//!
//! Widgets publish through a weak queue endpoint. The runner drains requests,
//! opens native windows and releases descendants before their parents. Content
//! handles input and returns updates while the runner owns native focus handoff.

mod action_button;
mod commands;
mod content;
mod drawing;
mod focus;
mod widget_constructors;
mod window;

pub(crate) use crate::popup::content::color_picker::ColorPickerPopup;
pub use crate::popup::content::color_picker::{ColorEditor, ColorEditorHandle};
pub use crate::popup::content::panel::{PopupPanel, PopupStyles};
pub use crate::widgets::overlays::protocol::update::{PopupClose, PopupUpdate};
pub use crate::widgets::overlays::requests::PopupQueueClosed;
pub use crate::widgets::overlays::source::PopupSourceId;
pub use action_button::{ActionButton, PanelReturn};
pub(crate) use commands::{PopupCommand, PopupOpen};
pub use commands::{PopupCommandProducer, PopupCommandQueue};
pub(crate) use content::{PopupAccessibilityInputs, PopupContent, PopupPaintInputs};
pub(crate) use drawing::material::PopupChrome;
pub(crate) use focus::OwnerInput;
pub(crate) use window::PopupWindow;
