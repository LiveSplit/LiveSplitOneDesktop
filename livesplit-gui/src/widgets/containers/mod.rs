//! Container and wrapper widgets: the building blocks that arrange, inset, align and
//! scroll other widgets.
//!
//! One file per widget, plus the code they share:
//!
//! * [`child_dispatch`]: event, focus and accessibility routing for multi-child containers.
//! * [`child_measurement`]: borrowed validation of cached child measurement inputs.
//! * [`layout_cache`]: shared validity, bounds and measurement-input publication.
//! * [`flex_layout`] and [`crate::widgets::containers::form_table::layout`]: the two Taffy-based layout engines and their caches.
//! * [`geometry`]: tiny rectangle and measurement helpers used by both engines.
//!
//! Only widgets, their style types and alignment enums are publicly re-exported. The
//! shared modules are implementation details of the widget layer.

pub(crate) mod editable_rows;
pub(crate) mod flex;
pub(crate) mod form_field;
pub(crate) mod form_table;
pub(crate) mod layout;
pub(crate) mod viewports;

mod align;
mod card;
pub(crate) mod child_dispatch;
mod padding;
mod spacer;

#[cfg(test)]
mod tests;

pub use crate::{
    appearance::styles::{TableColumn, TableStyle},
    widgets::containers::{
        editable_rows::{EditableTableBody, EditableTableRow, TableBodyInteraction},
        flex::{column::Column, flexible::Flexible, row::Row, wrap::Wrap},
        form_table::Table,
        viewports::{
            table::{TableViewport, TableViewportColors},
            vertical::{ScrollPanel, ScrollPosition, ScrollViewport},
        },
    },
};
pub use align::{Align, HorizontalAlign, VerticalAlign};
pub use card::{Card, CardStyle};
pub use padding::Padding;
pub use spacer::Spacer;
