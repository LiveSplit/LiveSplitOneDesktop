//! Windowless row stepping and bounded scans over borrowed selectable rows.
//!
//! Callers choose endpoint policy and normalize their initial selection explicitly.
//! This module owns no selection model, keyboard mapping, scrolling, redraw or
//! popup effects. Eligibility predicates must only observe the borrowed row data.

#[cfg(test)]
mod tests;

#[derive(Clone, Copy)]
pub(crate) enum RowDirection {
    Previous,
    Next,
}

#[derive(Clone, Copy)]
pub(crate) enum RowBoundary {
    Clamp,
    Wrap,
}

/// Step once in a contiguous range without allocating or narrowing row indices.
/// Empty ranges return `None`. Missing/out-of-range selection enters at the
/// direction's starting edge; callers that step *from* an edge supply that index.
pub(crate) fn adjacent_row(
    current: Option<usize>,
    count: usize,
    direction: RowDirection,
    boundary: RowBoundary,
) -> Option<usize> {
    let last = count.checked_sub(1)?;

    let Some(index) = current.filter(|&index| index < count) else {
        return Some(match direction {
            RowDirection::Previous => last,
            RowDirection::Next => 0,
        });
    };

    Some(match direction {
        RowDirection::Previous if index > 0 => index - 1,
        RowDirection::Next if index < last => index + 1,
        RowDirection::Previous => match boundary {
            RowBoundary::Clamp => 0,
            RowBoundary::Wrap => last,
        },
        RowDirection::Next => match boundary {
            RowBoundary::Clamp => last,
            RowBoundary::Wrap => 0,
        },
    })
}

/// Find the next eligible row, wrapping and examining at most one full circuit.
/// `current` identifies the caller's starting row. That row is considered last,
/// allowing a sole eligible row to remain selected. No eligible rows yields `None`.
pub(crate) fn wrapping_matching_row<T>(
    rows: &[T],
    current: usize,
    direction: RowDirection,
    eligible: impl Fn(&T) -> bool,
) -> Option<usize> {
    let mut cursor = Some(current);

    // Scan borrowed rows instead of allocating a separate list of eligible indices.
    for _ in rows {
        let index = adjacent_row(cursor, rows.len(), direction, RowBoundary::Wrap)?;

        if eligible(&rows[index]) {
            return Some(index);
        }

        cursor = Some(index);
    }

    None
}
