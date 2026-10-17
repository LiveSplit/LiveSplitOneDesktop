//! Container and wrapper widgets: the building blocks that arrange, inset, align and
//! scroll other widgets.
//!
//! One file per widget, plus the code they share:
//!
//! * [`child_dispatch`]: event, focus and accessibility routing for multi-child containers.
//! * [`flex_layout`] and [`table_layout`]: the two Taffy-based layout engines and their caches.
//! * [`geometry`]: tiny rectangle and measurement helpers used by both engines.
//!
//! Only widgets, their style types and alignment enums are publicly re-exported. The
//! shared modules are private implementation detail of this module.

mod align;
mod card;
mod child_dispatch;
mod column;
mod flex_layout;
mod flexible;
mod geometry;
mod padding;
mod row;
mod scroll_panel;
mod scroll_viewport;
mod spacer;
mod table;
mod table_layout;
mod table_style;
mod wrap;

pub use align::{Align, HorizontalAlign, VerticalAlign};
pub use card::{Card, CardStyle};
pub use column::Column;
pub use flexible::Flexible;
pub use padding::Padding;
pub use row::Row;
pub use scroll_panel::ScrollPanel;
pub use scroll_viewport::ScrollViewport;
pub use spacer::Spacer;
pub use table::Table;
pub use table_style::TableStyle;
pub use wrap::Wrap;
