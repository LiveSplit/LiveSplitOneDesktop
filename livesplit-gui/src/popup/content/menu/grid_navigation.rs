//! Bounded keyboard scans through enabled menu-grid buttons.
//!
//! The menu owns focus, activation and leaving the grid. These helpers only choose
//! another enabled button using the same effective column count as painting. They
//! allocate nothing and never wrap across a row or past the grid's vertical edge.

use crate::{interaction::list_navigation::RowDirection, widgets::PopupMenuButton};

pub(crate) fn enabled_edge(buttons: &[PopupMenuButton], direction: RowDirection) -> Option<usize> {
    match direction {
        RowDirection::Next => buttons.iter().position(|button| button.enabled),
        RowDirection::Previous => buttons.iter().rposition(|button| button.enabled),
    }
}

pub(crate) fn horizontal_neighbor(
    buttons: &[PopupMenuButton],
    columns: usize,
    current: usize,
    direction: RowDirection,
) -> Option<usize> {
    if current >= buttons.len() {
        return None;
    }

    let columns = columns.max(1).min(buttons.len());
    let start = current / columns * columns;
    let end = (start + columns).min(buttons.len());

    match direction {
        RowDirection::Next => (current + 1..end).find(|&index| buttons[index].enabled),
        RowDirection::Previous => (start..current).rev().find(|&index| buttons[index].enabled),
    }
}

pub(crate) fn vertical_neighbor(
    buttons: &[PopupMenuButton],
    columns: usize,
    current: usize,
    direction: RowDirection,
) -> Option<usize> {
    if current >= buttons.len() {
        return None;
    }

    let columns = columns.max(1).min(buttons.len());
    let column = current % columns;
    let rows = buttons.len().div_ceil(columns);
    let mut row = current / columns;

    loop {
        row = match direction {
            RowDirection::Next => row.checked_add(1).filter(|&next| next < rows)?,
            RowDirection::Previous => row.checked_sub(1)?,
        };

        let start = row * columns;

        // Prefer the same column, then its nearest enabled neighbor. A disabled
        // column or ragged last row must not make the other controls unreachable;
        // fully disabled rows are skipped. Stable ties prefer the left cell.
        if let Some(index) = (start..(start + columns).min(buttons.len()))
            .filter(|&index| buttons[index].enabled)
            .min_by_key(|&index| (index % columns).abs_diff(column))
        {
            return Some(index);
        }
    }
}
