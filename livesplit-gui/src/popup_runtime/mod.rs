//! Popup commands, content implementations and existing native-window policy.
//!
//! Widgets enqueue requests; the application runner owns native windows, drains
//! commands and resolves focus/teardown. This tree preserves that protocol during
//! relocation; native chrome, placement and initial-focus classification delegate
//! to platform/popup. Hierarchy transitions and content dispatch remain here;
//! explicit effects, a content trait and further backend isolation are later work.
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
    PopupCommand, drain_popup_commands, request_popup_close, request_popup_open,
};
pub use source::PopupSourceId;
pub(crate) use update::PopupUpdate;
pub(crate) use window::PopupWindow;
