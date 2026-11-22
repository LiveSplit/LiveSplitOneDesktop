//! Table colors, padding and sizing shared by widgets and their layout engine.
//!
//! This data lives apart from the widget so layout can depend on the style without
//! depending on the widget that uses the layout engine. It owns no palette selection,
//! rendering or layout behavior; callers supply styles and preserve field semantics.

use crate::appearance::styles::Insets;

/// Preferred logical width of one column. It takes at most half the table
/// on narrow surfaces; the other column receives the remaining space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TableColumn {
    Left(f32),
    Right(f32),
}

#[derive(Clone)]
pub struct TableStyle {
    pub odd_fill: crate::graphics::Color,
    pub even_fill: crate::graphics::Color,
    pub border: crate::graphics::Color,
    pub border_width: f32,
    pub left_cell_padding: Insets,
    pub right_cell_padding: Insets,
    pub min_row_height: f32,
    pub constrained_column: TableColumn,
}
