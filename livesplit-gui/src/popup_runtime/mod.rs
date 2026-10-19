//! Popup commands, content implementations and existing native-window policy.
//!
//! Widgets enqueue requests; the application runner owns native windows, drains
//! commands and resolves focus/teardown. Native chrome, placement and initial-focus
//! classification delegate to platform/popup. Hierarchy transitions and content
//! dispatch remain here; content must not interpret native handles itself.
//! Runtime entry points are re-exported here so callers retain their current paths.

mod color_picker;
mod commands;
mod drawing;
mod dropdown;
mod geometry;
mod menu;
mod source;
mod text_input_context_menu;
mod tooltip;
mod update;
mod window;

pub(crate) use commands::{
    PopupCommand, drain_popup_commands, request_dropdown_open, request_menu_open,
    request_popup_close, request_popup_open,
};
pub use source::PopupSourceId;
pub(crate) use update::PopupUpdate;
pub(crate) use window::{PopupPaintInputs, PopupWindow};
