//! Windowless checks that indexed row and grid lookups find what a scan of
//! every row or cell finds.
//!
//! The scans are the lookups menus used before their rows were indexed, kept
//! here as oracles. Fixtures choose rows, text scales and scroll offsets; no
//! fonts, display or timer participates.

use crate::{
    graphics::{Point, Rect},
    popup::content::menu::{
        layout::{action_grid_button_at, action_grid_button_rects, menu_entry_height},
        tests::*,
    },
};

/// The row under `point` as a scan from the top finds it: the first target
/// row containing it, stopping at the first row that starts below it. The
/// heights are summed here rather than taken from the menu's rows, so this
/// also checks the measured extents.
fn scanned_row(menu: &MenuPopup, point: Point) -> Option<usize> {
    let width = menu.logical_width as f32;

    if !menu.rows_viewport(width).contains(point) {
        return None;
    }

    let mut offset = 0.0;

    for (index, entry) in menu.rows.entries().iter().enumerate() {
        let height = menu_entry_height(entry, menu.text_scale);
        let row = Rect::from_xywh(
            0.0,
            MENU_PADDING + offset - menu.scroll_offset,
            width,
            height,
        );
        offset += height;

        match entry {
            PopupMenuEntry::Action { .. }
            | PopupMenuEntry::Submenu { .. }
            | PopupMenuEntry::ButtonGrid { .. }
            | PopupMenuEntry::Toggle { .. }
                if row.contains(point) =>
            {
                return Some(index);
            }
            _ if point.y < row.top => return None,
            _ => {}
        }
    }

    None
}

/// Every kind of row, with targets next to each other and next to rows that
/// are not targets, so that each kind of boundary occurs.
fn mixed_rows() -> Vec<PopupMenuEntry> {
    let grid = |columns, count| {
        PopupMenuEntry::button_grid(
            columns,
            (0..count).map(|id| PopupMenuButton::action(id, &PLUS_ICON, "fixture.cell", "")),
        )
    };

    let block = [
        PopupMenuEntry::action(1, "fixture.action"),
        PopupMenuEntry::action(2, "fixture.action"),
        PopupMenuEntry::header("fixture.header"),
        PopupMenuEntry::disabled_action(3, "fixture.disabled"),
        PopupMenuEntry::separator(),
        PopupMenuEntry::toggle(4, "fixture.left", 5, "fixture.right", MenuToggleSide::Left),
        PopupMenuEntry::submenu(
            "fixture.submenu",
            [PopupMenuEntry::action(6, "fixture.child")],
        ),
        grid(3, 5),
        PopupMenuEntry::separator(),
        PopupMenuEntry::separator(),
        grid(2, 0),
        PopupMenuEntry::header("fixture.header"),
    ];

    (0..4).flat_map(|_| block.clone()).collect()
}

/// Points just around a rectangle's edges, its center and the middle of
/// each edge, where rounding decides which side a point falls on.
fn points_around(rect: Rect) -> Vec<Point> {
    let around = |value: f32| [value.next_down(), value, value.next_up()];
    let xs = [
        around(rect.left),
        around(rect.center_x()),
        around(rect.right),
    ];
    let ys = [
        around(rect.top),
        around(rect.center_y()),
        around(rect.bottom),
    ];

    xs.iter()
        .flatten()
        .flat_map(|&x| ys.iter().flatten().map(move |&y| Point::new(x, y)))
        .collect()
}

#[test]
fn indexed_rows_find_the_row_a_scan_from_the_top_finds() {
    let queue = PopupCommandQueue::new();
    let mut overlaps = 0;

    // Fractional scales round row edges differently, so that one row's
    // bottom can fall a hair below the next row's top.
    for factor in [1.0, 1.1, 1.2, 1.25, 1.37, 1.5, 1.75, 2.0, 2.25, 3.1] {
        let scale = TextScale::new(factor).unwrap();
        let mut menu = long_menu_with(
            &queue,
            mixed_rows(),
            300.0,
            Appearance::Dark.with_text_scale(scale),
            false,
        );
        let max = menu.max_scroll_offset();
        assert!(max > 0.0, "the fixture scrolls at {factor}");

        for offset in [0.0, 13.37, max / 3.0, max - 0.1, max] {
            menu.scroll_offset = offset;

            for index in 0..menu.rows.entries().len() {
                let row = menu.item_rect(index, 200.0);

                if index + 1 < menu.rows.entries().len()
                    && row.bottom > menu.item_rect(index + 1, 200.0).top
                {
                    overlaps += 1;
                }

                for point in points_around(row) {
                    assert_eq!(
                        menu.hit_test(point),
                        scanned_row(&menu, point),
                        "row {index} at {factor}, scrolled by {offset}, at {point:?}"
                    );
                }
            }
        }
    }

    assert!(overlaps > 0, "the fixtures never overlap two rows");
}

#[test]
fn indexed_grid_cells_find_the_cell_a_scan_of_every_cell_finds() {
    for (columns, count) in [
        (0, 0),
        (1, 0),
        (1, 1),
        (1, 4),
        (3, 3),
        (3, 5),
        (3, 7),
        (4, 2),
        (8, 5),
        (2, 9),
    ] {
        let buttons: Vec<_> = (0..count)
            .map(|id| PopupMenuButton::action(id, &PLUS_ICON, "fixture.cell", ""))
            .collect();

        // From a grid too narrow for its gaps up to a wide one, at
        // fractional positions.
        for item in [
            Rect::from_xywh(0.0, 0.0, 10.0, 40.0),
            Rect::from_xywh(0.0, 6.0, 41.3, 76.0),
            Rect::from_xywh(0.0, 17.25, 200.0, 112.6),
            Rect::from_xywh(0.0, -3.7, 333.3, 300.0),
        ] {
            let mut points = points_around(item);

            for cell in action_grid_button_rects(item, columns, &buttons) {
                points.extend(points_around(cell));
            }

            for point in points {
                assert_eq!(
                    action_grid_button_at(item, columns, &buttons, point),
                    action_grid_button_rects(item, columns, &buttons)
                        .position(|cell| cell.contains(point)),
                    "{count} buttons in {columns} columns of {item:?} at {point:?}"
                );
            }
        }
    }
}

#[test]
fn painting_visits_every_row_that_reaches_into_the_viewport() {
    let queue = PopupCommandQueue::new();

    for factor in [1.0, 1.2, 1.37, 2.25] {
        let appearance = Appearance::Dark.with_text_scale(TextScale::new(factor).unwrap());

        // A menu that fits shows every row; a limited one shows some.
        for limit in [10_000.0, 300.0, 97.0] {
            let mut menu = long_menu_with(&queue, mixed_rows(), limit, appearance, false);
            let max = menu.max_scroll_offset();

            // Scrolled exactly to a row's top, the row before it ends at the
            // viewport's top edge.
            let row_tops = (0..menu.rows.entries().len())
                .filter_map(|index| menu.rows.span(index).map(|(top, _)| top))
                .filter(|&top| top <= max);

            for offset in [0.0, 13.37, max / 3.0, max].into_iter().chain(row_tops) {
                menu.scroll_offset = offset;
                let viewport = menu.rows_viewport(200.0);
                let visited = menu
                    .rows
                    .rows_between(viewport.top, viewport.bottom, offset);
                let visible: Vec<_> = (0..menu.rows.entries().len())
                    .filter(|&index| {
                        let row = menu.item_rect(index, 200.0);
                        row.bottom >= viewport.top && row.top <= viewport.bottom
                    })
                    .collect();

                let case = format!("at {factor}, limited to {limit}, scrolled by {offset}");
                assert!(!visible.is_empty(), "{case}");
                assert!(
                    visible.iter().all(|index| visited.contains(index)),
                    "{visited:?} misses some of {visible:?} {case}"
                );
                assert!(
                    visited.len() <= visible.len() + 1,
                    "{visited:?} visits far more than {visible:?} {case}"
                );
            }
        }
    }
}
