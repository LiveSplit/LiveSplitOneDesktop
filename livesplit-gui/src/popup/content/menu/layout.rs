//! The vertical extent of menu rows and the areas of the controls inside
//! them, from the entries and the text scale alone.
//!
//! This module does not own where a row is in the menu, scrolling or which
//! row the pointer is over; the menu derives those from these extents. Label
//! widths and horizontal text layout stay with the menu and its painting.

use crate::{
    appearance::theme::TextScale,
    graphics::Rect,
    widgets::{
        PopupMenuButton, PopupMenuEntry,
        overlays::popup_menu::geometry::{ACTION_ROW_HEIGHT, SEPARATOR_HEIGHT},
    },
};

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
/// This yields them lazily rather than collecting them. Hit testing runs on
/// every pointer move over a grid and only needs the first match, and
/// painting and accessibility pair each rectangle with its button, so none of
/// them needs a list of its own.
pub(crate) fn action_grid_button_rects(
    item_rect: Rect,
    columns: usize,
    buttons: &[PopupMenuButton],
) -> impl Iterator<Item = Rect> {
    let count = buttons.len();
    let grid_rect = menu_control_rect(item_rect);

    // Without buttons the range below is empty. Keep at least one column and
    // row anyway, so the unused sizes stay finite instead of dividing by zero.
    let columns = columns.clamp(1, count.max(1));
    let rows = count.div_ceil(columns).max(1);
    let button_width =
        ((grid_rect.width() - GRID_BUTTON_GAP * (columns - 1) as f32) / columns as f32).max(1.0);
    let button_height =
        ((grid_rect.height() - GRID_BUTTON_GAP * (rows - 1) as f32) / rows as f32).max(1.0);

    (0..count).map(move |index| {
        let row = index / columns;
        let column = index % columns;
        let left = grid_rect.left + column as f32 * (button_width + GRID_BUTTON_GAP);
        let top = grid_rect.top + row as f32 * (button_height + GRID_BUTTON_GAP);
        let right = if column + 1 == columns {
            grid_rect.right
        } else {
            left + button_width
        };

        let bottom = if row + 1 == rows {
            grid_rect.bottom
        } else {
            top + button_height
        };

        Rect::from_xywh(left, top, (right - left).max(1.0), (bottom - top).max(1.0))
    })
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
