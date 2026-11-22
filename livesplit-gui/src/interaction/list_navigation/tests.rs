//! Row-selection outcomes without widgets, windows or native input services.
//!
//! Fixtures exercise explicit direction/endpoint policy and borrowed eligibility.
//! Selection publication, scrolling and redraw contracts belong to consumer tests.

use crate::interaction::list_navigation::*;

#[test]
fn adjacent_rows_preserve_edge_entry_wrap_clamp_and_full_width_indices() {
    use RowBoundary::{Clamp, Wrap};
    use RowDirection::{Next, Previous};

    for (current, direction, boundary, expected) in [
        (None, Previous, Wrap, 2),
        (None, Next, Wrap, 0),
        (Some(0), Previous, Wrap, 2),
        (Some(2), Next, Wrap, 0),
        (Some(0), Previous, Clamp, 0),
        (Some(2), Next, Clamp, 2),
        (Some(1), Previous, Clamp, 0),
        (Some(1), Next, Clamp, 2),
        (Some(usize::MAX), Previous, Wrap, 2),
        (Some(usize::MAX), Next, Clamp, 0),
    ] {
        assert_eq!(
            adjacent_row(current, 3, direction, boundary),
            Some(expected)
        );
    }

    for direction in [Previous, Next] {
        for boundary in [Clamp, Wrap] {
            assert_eq!(adjacent_row(None, 0, direction, boundary), None);
            assert_eq!(adjacent_row(None, 1, direction, boundary), Some(0));
            assert_eq!(adjacent_row(Some(0), 1, direction, boundary), Some(0));
        }
    }

    // This virtual range allocates no rows and exceeds the signed-index domain.
    // Branching before arithmetic keeps endpoint operations from overflowing.
    let last = usize::MAX - 1;
    assert_eq!(adjacent_row(Some(last), usize::MAX, Next, Wrap), Some(0));

    assert_eq!(
        adjacent_row(Some(last), usize::MAX, Next, Clamp),
        Some(last)
    );

    assert_eq!(
        adjacent_row(Some(0), usize::MAX, Previous, Wrap),
        Some(last)
    );

    assert_eq!(
        adjacent_row(Some(last - 1), usize::MAX, Next, Wrap),
        Some(last)
    );
}

#[test]
fn matching_rows_skip_gaps_wrap_and_retain_a_sole_eligible_row() {
    let rows = [false, true, false, false, true, false];

    for (current, next, previous) in [
        (0, 1, 4),
        (1, 4, 4),
        (2, 4, 1),
        (3, 4, 1),
        (4, 1, 1),
        (5, 1, 4),
    ] {
        assert_eq!(
            wrapping_matching_row(&rows, current, RowDirection::Next, |&row| row),
            Some(next)
        );

        assert_eq!(
            wrapping_matching_row(&rows, current, RowDirection::Previous, |&row| row),
            Some(previous)
        );
    }

    for direction in [RowDirection::Previous, RowDirection::Next] {
        assert_eq!(
            wrapping_matching_row(&[] as &[bool], 0, direction, |&row| row),
            None
        );

        assert_eq!(
            wrapping_matching_row(&[false, false], 0, direction, |&row| row),
            None
        );

        assert_eq!(
            wrapping_matching_row(&[false, true, false], 1, direction, |&row| row),
            Some(1)
        );
    }
}
