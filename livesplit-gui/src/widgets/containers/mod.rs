//! Container and wrapper widgets: the building blocks that arrange, inset, align and
//! scroll other widgets.
//!
//! One file per widget, plus the code they share:
//!
//! * [`child_dispatch`]: event, focus and accessibility routing for multi-child containers.
//! * [`child_measurement`]: borrowed validation of cached child measurement inputs.
//! * [`layout_cache`]: shared validity, bounds and measurement-input publication.
//! * [`flex_layout`] and [`table_layout`]: the two Taffy-based layout engines and their caches.
//! * [`geometry`]: tiny rectangle and measurement helpers used by both engines.
//!
//! Only widgets, their style types and alignment enums are publicly re-exported. The
//! shared modules are implementation details of the widget layer.

mod align;
mod card;
pub(crate) mod child_dispatch;
mod child_measurement;
mod column;
mod editable_table_body;
mod flex_layout;
mod flexible;
pub(crate) mod geometry;
mod layout_cache;
mod padding;
mod row;
mod scroll_panel;
mod scroll_viewport;
pub(crate) mod scrollbar;
mod spacer;
mod table;
mod table_layout;
mod table_viewport;
mod wheel_gesture;
mod wrap;

#[cfg(test)]
mod layout_tests;
#[cfg(test)]
mod routing_tests;
#[cfg(test)]
mod scroll_command_tests;
#[cfg(test)]
mod wheel_tests;

pub use crate::style_model::{TableColumn, TableStyle};
pub use align::{Align, HorizontalAlign, VerticalAlign};
pub use card::{Card, CardStyle};
pub use column::Column;
pub use editable_table_body::{EditableTableBody, EditableTableRow, TableBodyInteraction};
pub use flexible::Flexible;
pub use padding::Padding;
pub use row::Row;
pub use scroll_panel::ScrollPanel;
pub use scroll_viewport::ScrollViewport;
pub use spacer::Spacer;
pub use table::Table;
pub use table_viewport::{TableViewport, TableViewportColors};
pub use wrap::Wrap;
