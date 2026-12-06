//! Where an open menu's rows are and the areas of the controls inside them.
//!
//! `Rows` owns the entries a menu opened with and measures their vertical
//! extents once, from the entries and the opening text scale alone; rows are
//! then placed by projecting those extents through the menu's padding, width
//! and scroll offset. This module does not own the scroll offset, the
//! viewport, selection or what a row does; the menu keeps those. Label widths
//! and horizontal text layout stay with the menu and its painting.

use crate::{
    appearance::theme::TextScale,
    graphics::{Point, Rect},
    widgets::{
        PopupMenuButton, PopupMenuEntry,
        overlays::popup_menu::geometry::{ACTION_ROW_HEIGHT, MENU_PADDING, SEPARATOR_HEIGHT},
    },
};
use std::ops::Range;

/// The rows one menu opened with, and where each of them is.
///
/// A menu's rows never change while it is open: a submenu is a menu of its
/// own, a replacement opens a new menu, and a text scale change dismisses the
/// menu tree before anything opens again. So the extents are measured once
/// here, and sizing, scrolling, input and anchoring read them instead of
/// summing row heights again: a row's place, the menu's height and the
/// scroll bound every glide frame asks for cost the same in a long menu as
/// in a short one. Owning the entries keeps them from changing behind the
/// measured extents.
pub(crate) struct Rows {
    entries: Vec<PopupMenuEntry>,
    /// One extent per entry, in the same order.
    extents: Vec<Extent>,
    /// The height of all rows together, in logical pixels.
    height: f32,
    /// Whether any row shows an icon, which moves every row's label to the
    /// right (see `label_x`).
    has_icons: bool,
}

/// Where a row is in the unscrolled column of rows, in logical pixels.
#[derive(Clone, Copy)]
struct Extent {
    /// How far below the first row's top this row's top is: the heights of
    /// the rows before it, summed in order.
    top: f32,
    /// The row's own height. It is kept rather than taken as the difference
    /// to the next row's top, which differs from it by a rounding error at
    /// fractional text scales.
    height: f32,
}

impl Rows {
    /// Measure `entries` at `scale`, the text scale the menu opens with.
    pub(crate) fn new(entries: Vec<PopupMenuEntry>, scale: TextScale) -> Self {
        let mut height = 0.0;

        let extents = entries
            .iter()
            .map(|entry| {
                let extent = Extent {
                    top: height,
                    height: menu_entry_height(entry, scale),
                };
                height += extent.height;
                extent
            })
            .collect();

        Self {
            has_icons: entries.iter().any(|entry| entry.icon().is_some()),
            entries,
            extents,
            height,
        }
    }

    pub(crate) fn entries(&self) -> &[PopupMenuEntry] {
        &self.entries
    }

    pub(crate) fn entry(&self, index: usize) -> Option<&PopupMenuEntry> {
        self.entries.get(index)
    }

    /// The height of all rows together, without the menu's padding.
    pub(crate) fn height(&self) -> f32 {
        self.height
    }

    pub(crate) fn has_icons(&self) -> bool {
        self.has_icons
    }

    /// The top and bottom of the row at `index` in the unscrolled column of
    /// rows, measured from the first row's top.
    pub(crate) fn span(&self, index: usize) -> Option<(f32, f32)> {
        let extent = self.extents.get(index)?;
        Some((extent.top, extent.top + extent.height))
    }

    /// The row at `index` in a menu `width` wide whose rows are scrolled up
    /// by `scroll_offset`, in the menu's logical coordinates.
    ///
    /// Input, painting, assistive technology and submenu and help anchors
    /// all place rows through this one projection, so a row's edges round
    /// the same way for each of them.
    ///
    /// # Panics
    ///
    /// Panics if there is no row at `index`; callers hold indices of this
    /// menu's own rows.
    pub(crate) fn rect(&self, index: usize, width: f32, scroll_offset: f32) -> Rect {
        let extent = self.extents[index];
        Rect::from_xywh(
            0.0,
            MENU_PADDING + extent.top - scroll_offset,
            width,
            extent.height,
        )
    }

    /// The rows that may contain a point `y` logical pixels down a menu whose
    /// rows are scrolled up by `scroll_offset`, in order, found by binary
    /// search: the last row whose top is at or above `y`, after the row
    /// before it.
    ///
    /// At fractional text scales a row's rounded bottom (see `rect`) can lie
    /// a hair below the next row's top. The earlier row of such an overlap
    /// comes first, so callers taking the first row that contains the point
    /// resolve it as a scan from the top would. No row before these two can
    /// reach `y`: every row is at least a separator tall, far more than such
    /// a rounding error. That holds until positions reach tens of millions
    /// of logical pixels, where `f32` rounding grows to a separator's
    /// height; a menu's rows stay far below that at any realistic text
    /// scale.
    pub(crate) fn rows_near(&self, y: f32, scroll_offset: f32) -> Range<usize> {
        let starting_above = self
            .extents
            .partition_point(|extent| MENU_PADDING + extent.top - scroll_offset <= y);

        starting_above.saturating_sub(2)..starting_above
    }

    /// The rows that may show between `top` and `bottom`, inclusive, in a
    /// menu whose rows are scrolled up by `scroll_offset`, found by binary
    /// search. Every row reaching into that span is in the range; its first
    /// row may end just above it (see `rows_near`).
    pub(crate) fn rows_between(&self, top: f32, bottom: f32, scroll_offset: f32) -> Range<usize> {
        let start = self.rows_near(top, scroll_offset).start;
        let end = self
            .extents
            .partition_point(|extent| MENU_PADDING + extent.top - scroll_offset <= bottom);

        start..end.max(start)
    }
}

/// The space between neighboring buttons of a button grid, horizontally and
/// vertically, in logical pixels, so that adjacent buttons read and hit test
/// as separate targets.
const GRID_BUTTON_GAP: f32 = 8.0;

/// The height of one row of grid buttons, in logical pixels. Unlike the
/// text rows' heights, it does not grow with the system text size.
const GRID_BUTTON_HEIGHT: f32 = 28.0;

/// The height of a section header row at the default text size, in logical
/// pixels. `TextScale::control_extent` grows it with larger text and never
/// shrinks it.
const HEADER_ROW_HEIGHT: f32 = 28.0;

/// The height of a two-way toggle row at the default text size, in logical
/// pixels: inside the control insets, the segmented control is then as tall
/// as an action row. Larger text grows the whole row through
/// `TextScale::control_extent` while the insets stay fixed, so the control
/// becomes slightly taller than a scaled action row.
const TOGGLE_ROW_HEIGHT: f32 = ACTION_ROW_HEIGHT + 2.0 * CONTROL_INSET_Y;

/// How far a row's control sits inside the row horizontally, in logical
/// pixels, near the inset of ordinary row labels (`LABEL_MARGIN`).
const CONTROL_INSET_X: f32 = 12.0;

/// How far a row's control sits inside the row vertically, in logical
/// pixels. It does not grow with the text size.
const CONTROL_INSET_Y: f32 = 4.0;

pub(crate) fn menu_entry_height(entry: &PopupMenuEntry, scale: TextScale) -> f32 {
    match entry {
        PopupMenuEntry::Action { .. } | PopupMenuEntry::Submenu { .. } => {
            scale.control_extent(ACTION_ROW_HEIGHT)
        }
        PopupMenuEntry::Header { .. } => scale.control_extent(HEADER_ROW_HEIGHT),
        // The buttons and the gaps between them, inside the row's control
        // insets (see menu_control_rect).
        PopupMenuEntry::ButtonGrid { columns, buttons } => {
            let rows = buttons.len().max(1).div_ceil((*columns).max(1));
            GRID_BUTTON_HEIGHT * rows as f32
                + GRID_BUTTON_GAP * rows.saturating_sub(1) as f32
                + 2.0 * CONTROL_INSET_Y
        }
        PopupMenuEntry::Toggle { .. } => scale.control_extent(TOGGLE_ROW_HEIGHT),
        PopupMenuEntry::Separator => SEPARATOR_HEIGHT,
    }
}

/// The rectangles of a button grid's buttons, in button order.
///
/// This yields them lazily rather than collecting them. Painting,
/// accessibility and help anchors pair each rectangle with its button, so
/// none of them needs a list of its own.
pub(crate) fn action_grid_button_rects(
    item_rect: Rect,
    columns: usize,
    buttons: &[PopupMenuButton],
) -> impl Iterator<Item = Rect> {
    let cells = GridCells::new(item_rect, columns, buttons.len());
    (0..cells.count).map(move |index| cells.rect(index))
}

/// The button of a grid in `item_rect` that contains `point`, if any.
pub(crate) fn action_grid_button_at(
    item_rect: Rect,
    columns: usize,
    buttons: &[PopupMenuButton],
    point: Point,
) -> Option<usize> {
    GridCells::new(item_rect, columns, buttons.len()).button_at(point)
}

/// Where the cells of a button grid are inside its row.
///
/// Buttons fill the row's control area column by column and row by row,
/// separated by `GRID_BUTTON_GAP`; the last column and row take what the
/// others leave, and a short last row leaves its trailing cells empty.
#[derive(Clone, Copy)]
struct GridCells {
    area: Rect,
    count: usize,
    columns: usize,
    rows: usize,
    button_width: f32,
    button_height: f32,
}

impl GridCells {
    fn new(item_rect: Rect, columns: usize, count: usize) -> Self {
        let area = menu_control_rect(item_rect);

        // Without buttons no cell exists. Keep at least one column and row
        // anyway, so the unused sizes stay finite instead of dividing by zero.
        let columns = columns.clamp(1, count.max(1));
        let rows = count.div_ceil(columns).max(1);

        Self {
            area,
            count,
            columns,
            rows,
            button_width: ((area.width() - GRID_BUTTON_GAP * (columns - 1) as f32)
                / columns as f32)
                .max(1.0),
            button_height: ((area.height() - GRID_BUTTON_GAP * (rows - 1) as f32) / rows as f32)
                .max(1.0),
        }
    }

    /// Where the cells in `column` start horizontally.
    fn left(&self, column: usize) -> f32 {
        self.area.left + column as f32 * (self.button_width + GRID_BUTTON_GAP)
    }

    /// Where the cells in `row` start vertically.
    fn top(&self, row: usize) -> f32 {
        self.area.top + row as f32 * (self.button_height + GRID_BUTTON_GAP)
    }

    fn rect(&self, index: usize) -> Rect {
        let row = index / self.columns;
        let column = index % self.columns;
        let left = self.left(column);
        let top = self.top(row);
        let right = if column + 1 == self.columns {
            self.area.right
        } else {
            left + self.button_width
        };

        let bottom = if row + 1 == self.rows {
            self.area.bottom
        } else {
            top + self.button_height
        };

        Rect::from_xywh(left, top, (right - left).max(1.0), (bottom - top).max(1.0))
    }

    /// The cell containing `point`, found without visiting every cell: hit
    /// testing runs on every pointer move over a grid.
    ///
    /// Cells start further right with each column and further down with
    /// each row, and each is narrower and shorter than the step to the next,
    /// so only the last column and row starting at or before the point can
    /// contain it. That cell decides with the same rectangle painting uses,
    /// so a gap or a missing cell of a short last row contains nothing. As
    /// with rows (see `Rows::rows_near`), this assumes `f32` rounding stays
    /// far below the gap between cells, which holds for any grid that fits
    /// on a monitor.
    fn button_at(&self, point: Point) -> Option<usize> {
        let column = last_at_or_before(self.columns, |column| self.left(column), point.x)?;
        let row = last_at_or_before(self.rows, |row| self.top(row), point.y)?;
        let index = row * self.columns + column;

        (index < self.count && self.rect(index).contains(point)).then_some(index)
    }
}

/// The last of `count` increasing positions, `position(0)` onwards, that is
/// at or before `value`, by binary search.
fn last_at_or_before(count: usize, position: impl Fn(usize) -> f32, value: f32) -> Option<usize> {
    let (mut low, mut high) = (0, count);

    while low < high {
        let middle = low + (high - low) / 2;

        if position(middle) <= value {
            low = middle + 1;
        } else {
            high = middle;
        }
    }

    low.checked_sub(1)
}

/// The left and right sides of the toggle in `item_rect`. They meet at the
/// control's center, so the pointer, painting and assistive technology agree
/// on where one side ends and the other begins.
pub(crate) fn toggle_halves(item_rect: Rect) -> [Rect; 2] {
    let area = menu_control_rect(item_rect);
    let seam = area.center_x();

    [
        Rect::from_ltrb(area.left, area.top, seam, area.bottom),
        Rect::from_ltrb(seam, area.top, area.right, area.bottom),
    ]
}

/// The area a row's control (a toggle or a button grid) fills: the row less
/// `CONTROL_INSET_X` and `CONTROL_INSET_Y` on each side.
pub(crate) fn menu_control_rect(item_rect: Rect) -> Rect {
    Rect::from_xywh(
        item_rect.left + CONTROL_INSET_X,
        item_rect.top + CONTROL_INSET_Y,
        (item_rect.width() - 2.0 * CONTROL_INSET_X).max(1.0),
        (item_rect.height() - 2.0 * CONTROL_INSET_Y).max(1.0),
    )
}
