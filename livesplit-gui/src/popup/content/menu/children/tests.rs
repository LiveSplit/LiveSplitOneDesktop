//! Explicit menu tooltip font inputs and logical/desktop placement contracts.
//!
//! These tests shape embedded text but create no native popup or owner. Font
//! absence is explicit and cannot be filled by another runtime's manager. Synthetic
//! owner IDs never reach native APIs; descendant effects use owned fixture queues.

use crate::{
    FontContext, WindowId,
    appearance::theme::{Appearance, AppearanceHandle, LiveAppearance},
    graphics::{icons::PLUS_ICON, text::FontMgr},
    interaction::events::{ElementState, MouseButton, NamedKey},
    popup::{
        PopupCommandProducer,
        commands::{PopupCommand, PopupCommandQueue, PopupOpen},
        content::{
            PopupContent,
            menu::{
                ScreenBounds,
                children::*,
                tests::{grid_menu, key},
            },
            menu_pointer::PointerMenu,
        },
    },
    widgets,
};
use std::time::Duration;

#[test]
fn grid_button_help_anchors_to_its_own_cell_at_the_menu_scale() {
    let queue = PopupCommandQueue::new();
    let mut popup = grid_menu(&queue, &[true, true, true], 3);
    popup.fonts = Some(FontContext::new(FontMgr::new()));
    popup.surface.screen_position = PhysicalPosition::new(-800, 150);
    popup.surface.scale_factor = 1.25;
    let target = MenuTooltipTarget::GridButton(0, 0);
    let (_, request) = popup
        .tooltip_request(target, "fixture.help wider than its action button")
        .unwrap();
    let widgets::PopupMenuEntry::ButtonGrid { columns, buttons } = &popup.rows.entries()[0] else {
        panic!("the fixture starts with a grid");
    };
    let rect = action_grid_button_rects(
        popup.item_rect(0, popup.logical_width as f32),
        *columns,
        buttons,
    )
    .next()
    .expect("the fixture's grid has buttons");

    let anchor = rect.with_outset((0.0, request.style.offset_y));
    assert_eq!(request.anchor.rect, anchor);
    assert_eq!(
        request.anchor.screen_position,
        PhysicalPosition::new(
            popup.surface.screen_position.x
                + (f64::from(anchor.left) * popup.surface.scale_factor).round() as i32,
            popup.surface.screen_position.y
                + (f64::from(anchor.top) * popup.surface.scale_factor).round() as i32,
        )
    );
}

#[test]
fn keyboard_grid_tooltips_follow_focus_and_do_not_reopen_at_a_clamped_edge() {
    let queue = PopupCommandQueue::new();
    let mut popup = grid_menu(&queue, &[true, false, true], 3);
    popup.fonts = Some(FontContext::new(FontMgr::new()));
    popup.handle_keyboard_input(&key(NamedKey::Home));
    assert!(popup.tooltip.open_target() == Some(MenuTooltipTarget::GridButton(0, 0)));
    let first = popup
        .tooltip
        .open_source()
        .cloned()
        .expect("Home opens the focused control's tooltip");

    assert!(
        matches!(&queue.drain()[..], [PopupCommand::Open { popup: PopupOpen::Prepared(tooltip) }]
        if tooltip.source_matches(&first))
    );

    for _ in 0..2 {
        assert!(
            !popup
                .handle_keyboard_input(&key(NamedKey::ArrowLeft))
                .redraw_popup
        );

        assert!(
            popup
                .tooltip
                .open_source()
                .is_some_and(|source| source.matches(&first))
        );

        assert!(
            queue.drain().is_empty(),
            "unchanged focus must retain its tooltip window"
        );
    }

    popup.handle_keyboard_input(&key(NamedKey::ArrowRight));
    assert!(popup.tooltip.open_target() == Some(MenuTooltipTarget::GridButton(0, 2)));

    assert!(
        matches!(&queue.drain()[..], [PopupCommand::Close { source_id }, PopupCommand::Open {
        popup: PopupOpen::Prepared(tooltip)
    }] if source_id.matches(&first) && !tooltip.source_matches(&first))
    );

    popup.handle_keyboard_input(&key(NamedKey::ArrowDown));
    assert!(matches!(&queue.drain()[..], [PopupCommand::Close { .. }]));
    assert!(popup.tooltip.open_target().is_none() && popup.tooltip.open_source().is_none());
}

/// A 200 wide menu with one action.
fn menu(
    fonts: Option<FontContext>,
    appearance: AppearanceHandle,
    producer: PopupCommandProducer,
) -> MenuPopup {
    menu_with(
        vec![PopupMenuEntry::action(7, "fixture.action")],
        200.0,
        fonts,
        appearance,
        producer,
    )
}

/// A menu opened with `entries` at `logical_width`. A menu's rows are fixed
/// when it opens, so fixtures choose them here rather than replacing them on
/// an open menu.
fn menu_with(
    entries: Vec<PopupMenuEntry>,
    logical_width: f64,
    fonts: Option<FontContext>,
    appearance: AppearanceHandle,
    producer: PopupCommandProducer,
) -> MenuPopup {
    MenuPopup::new(
        PopupMenuPopupRequest {
            entries,
            anchor: PopupAnchor::Point(Point::new(5.0, 6.0)),
            screen_position: PhysicalPosition::new(-200, 350),
            logical_width,

            max_logical_height: None,
            initial_selection: widgets::PopupMenuInitialSelection::None,
        },
        fonts,
        appearance,
        producer,
        false,
    )
}

#[test]
fn a_clipped_menu_caption_and_its_description_share_one_tooltip() {
    let queue = PopupCommandQueue::new();
    let caption = "fixture.path.with.a.long.common.prefix.and.a.distinct.filename";
    let menu_at = |logical_width| {
        menu_with(
            vec![
                PopupMenuEntry::action(1, caption).with_tooltip("fixture.description"),
                PopupMenuEntry::action(2, caption),
                PopupMenuEntry::action(3, caption).with_tooltip(caption),
            ],
            logical_width,
            Some(FontContext::new(FontMgr::new())),
            LiveAppearance::new(Appearance::Dark).reader(),
            queue.producer(),
        )
    };
    let menu = menu_at(80.0);
    let target = MenuTooltipTarget::Entry;
    assert!(
        menu.tooltip_text(target(0))
            .unwrap()
            .matches(&format!("{caption}\nfixture.description"))
    );
    assert!(menu.tooltip_text(target(1)).unwrap().matches(caption));
    assert!(menu.tooltip_text(target(2)).unwrap().matches(caption));

    let menu = menu_at(1000.0);
    assert!(
        menu.tooltip_text(target(0))
            .unwrap()
            .matches("fixture.description")
    );
    assert!(menu.tooltip_text(target(1)).is_none());
}

#[test]
fn omitted_fonts_keep_tooltip_measurement_unavailable() {
    let queue = PopupCommandQueue::new();

    let _other_menu = menu(
        Some(FontContext::new(FontMgr::new())),
        LiveAppearance::new(Appearance::Dark).reader(),
        queue.producer(),
    );

    let without_fonts = menu(
        None,
        LiveAppearance::new(Appearance::Dark).reader(),
        queue.producer(),
    );

    assert!(
        without_fonts
            .tooltip_request(MenuTooltipTarget::Entry(0), "fixture.tooltip")
            .is_none()
    );
}

#[test]
fn supplied_fonts_measure_tooltips_and_preserve_placement_and_source_identity() {
    let queue = PopupCommandQueue::new();

    let menu = menu(
        Some(FontContext::new(FontMgr::new())),
        LiveAppearance::new(Appearance::Dark).reader(),
        queue.producer(),
    );

    let (first_source, short) = menu
        .tooltip_request(MenuTooltipTarget::Entry(0), "short")
        .expect("an existing menu row with supplied fonts can measure a tooltip");
    let (second_source, wrapped) = menu.tooltip_request(MenuTooltipTarget::Entry(0),
        "wrapped tooltip words wrapped tooltip words wrapped tooltip words wrapped tooltip words wrapped tooltip words")
        .expect("an existing menu row with supplied fonts can measure wrapped text");
    assert!(!first_source.matches(&second_source));
    assert!(short.logical_width > 0.0);
    assert!(wrapped.logical_width > short.logical_width);
    assert!(wrapped.logical_width <= wrapped.style.max_width as f64);
    assert!(wrapped.logical_height > short.logical_height);

    for request in [short, wrapped] {
        let row = menu.item_rect(0, menu.logical_width as f32);

        let anchor = row.with_outset((0.0, request.style.offset_y));
        assert_eq!(request.anchor.rect, anchor);
        assert_eq!(
            request.anchor.screen_position,
            PhysicalPosition::new(
                menu.surface.screen_position.x + anchor.left.round() as i32,
                menu.surface.screen_position.y + anchor.top.round() as i32,
            )
        );
    }
}

#[test]
fn tooltip_requests_snapshot_the_originating_appearance_at_construction() {
    let queue = PopupCommandQueue::new();
    let fonts = FontContext::new(FontMgr::new());
    let mut owner = LiveAppearance::new(Appearance::Dark);
    let popup = menu(Some(fonts.clone()), owner.reader(), queue.producer());
    let (original_source, original) = popup
        .tooltip_request(MenuTooltipTarget::Entry(0), "fixture.tooltip")
        .expect("the supplied fonts measure the fixture tooltip");

    let geometry = (
        original.anchor,
        original.logical_width,
        original.logical_height,
    );

    for appearance in [Appearance::Light, Appearance::Dark] {
        owner.set(appearance);
        let (source, request) = popup
            .tooltip_request(MenuTooltipTarget::Entry(0), "fixture.tooltip")
            .expect("the same row remains measurable after a preference preview");
        assert!(!source.matches(&original_source));
        assert_eq!(request.style.text, appearance.tooltip_style().text);

        assert_eq!(
            request.style.background,
            appearance.tooltip_style().background
        );

        assert_eq!(
            (
                request.anchor,
                request.logical_width,
                request.logical_height
            ),
            geometry
        );

        assert_eq!(request.text, original.text);
        assert_eq!(original.style.text, Appearance::Dark.tooltip_style().text);

        assert_eq!(
            original.style.background,
            Appearance::Dark.tooltip_style().background
        );
    }

    owner.set(Appearance::Light);

    let independent = menu(
        Some(fonts),
        LiveAppearance::new(Appearance::Dark).reader(),
        queue.producer(),
    );

    let (_, request) = independent
        .tooltip_request(MenuTooltipTarget::Entry(0), "fixture.tooltip")
        .expect("the independent menu has its own explicit inputs");
    assert_eq!(request.style.text, original.style.text);
    drop(owner);
    let (_, retained) = popup
        .tooltip_request(MenuTooltipTarget::Entry(0), "fixture.tooltip")
        .expect("a retained menu reader outlives its publisher");
    assert_eq!(retained.style.text, Appearance::Light.tooltip_style().text);
}

#[test]
fn submenu_requests_and_closes_keep_fifo_and_the_originating_queue() {
    let queue = PopupCommandQueue::new();
    let independent = PopupCommandQueue::new();
    let appearance = LiveAppearance::new(Appearance::Dark);
    let mut parent = menu_with(
        vec![PopupMenuEntry::submenu(
            "fixture.parent",
            [PopupMenuEntry::submenu(
                "fixture.child",
                [PopupMenuEntry::action(9, "fixture.grandchild")],
            )],
        )],
        200.0,
        None,
        appearance.reader(),
        queue.producer(),
    );
    // These IDs distinguish parent/child requests without creating native windows.
    let parent_owner = WindowId::from_raw(44);
    let child_owner = WindowId::from_raw(45);
    parent.surface.window_id = Some(parent_owner);
    assert!(parent.open_submenu(0, PopupMenuInitialSelection::None));
    let source = parent
        .submenu_source()
        .cloned()
        .expect("the child was requested");

    assert!(
        !parent.open_submenu(0, PopupMenuInitialSelection::None),
        "an unchanged child is not requested twice"
    );

    assert!(parent.close_child_popup());
    assert!(!parent.close_child_popup());
    let snapshot = queue.drain();
    let [
        PopupCommand::Open {
            popup:
                PopupOpen::Menu {
                    source_id,
                    owner_window_id,
                    request,
                    producer,
                },
        },
        PopupCommand::Close { source_id: closed },
    ] = <[_; 2]>::try_from(snapshot)
        .unwrap_or_else(|_| panic!("the fixture requests one child, then its close"))
    else {
        panic!("submenu open must precede its matching close");
    };

    assert!(source_id.matches(&source));
    assert!(closed.matches(&source));
    assert_eq!(owner_window_id, parent_owner);
    assert!(request.is_submenu());
    assert_eq!(request.logical_width, parent.logical_width);
    // The child opens beside its parent's whole width, less the overlap on
    // each side, so a flip puts it left of the parent rather than over it.
    assert_eq!(
        request.anchor,
        PopupAnchor::Beside(
            parent
                .item_rect(0, parent.logical_width as f32)
                .with_inset((SUBMENU_OVERLAP, -MENU_PADDING))
        )
    );
    assert!(request.entries == parent.submenu_entries(0).expect("the row is a submenu").0);
    let mut child = MenuPopup::new(*request, None, appearance.reader(), producer, false);
    drop(parent);
    child.surface.window_id = Some(child_owner);
    assert!(child.open_submenu(0, PopupMenuInitialSelection::None));
    assert!(matches!(&queue.drain()[..], [PopupCommand::Open {
        popup: PopupOpen::Menu { owner_window_id, request, .. }
    }] if *owner_window_id == child_owner && request.is_submenu()));
    assert!(independent.drain().is_empty());
    assert!(queue.drain().is_empty());
}

#[test]
fn help_and_submenus_anchor_where_the_scrolled_menu_places_their_rows() {
    let queue = PopupCommandQueue::new();
    let mut entries: Vec<_> = (0..8)
        .map(|id| PopupMenuEntry::action(id, "fixture.action"))
        .collect();
    entries.push(PopupMenuEntry::button_grid(
        2,
        (0..3).map(|id| widgets::PopupMenuButton::action(id, &PLUS_ICON, "fixture.cell", "")),
    ));
    entries.push(PopupMenuEntry::submenu(
        "fixture.submenu",
        [PopupMenuEntry::action(9, "fixture.child")],
    ));

    // A fractional text scale and offset make rounding differences between
    // ways of placing a row visible.
    let scale = theme::TextScale::new(1.37).unwrap();
    let mut popup = menu_with(
        entries,
        200.0,
        Some(FontContext::new(FontMgr::new())),
        LiveAppearance::new(Appearance::Dark.with_text_scale(scale)).reader(),
        queue.producer(),
    );
    popup.surface.window_id = Some(WindowId::from_raw(46));
    popup.limit_height(150.0);
    popup.scroll_offset = popup.max_scroll_offset() - 0.37;
    assert!(popup.scroll_offset > 0.0, "the fixture scrolls");
    let row = |index| popup.item_rect(index, 200.0);
    let viewport = popup.rows_viewport(200.0);

    let (_, request) = popup
        .tooltip_request(MenuTooltipTarget::Entry(9), "fixture.help")
        .unwrap();
    assert!(viewport.contains(row(9).center()), "the row is visible");
    let outset = (0.0, request.style.offset_y);
    assert_eq!(request.anchor.rect, row(9).with_outset(outset));

    let (_, request) = popup
        .tooltip_request(MenuTooltipTarget::GridButton(8, 2), "fixture.help")
        .unwrap();
    let widgets::PopupMenuEntry::ButtonGrid { columns, buttons } = &popup.rows.entries()[8] else {
        panic!("the ninth row is a grid");
    };
    let cell = action_grid_button_rects(row(8), *columns, buttons)
        .nth(2)
        .unwrap();
    assert!(viewport.contains(cell.center()), "the cell is visible");
    assert_eq!(
        request.anchor.rect,
        cell.with_outset((0.0, request.style.offset_y))
    );

    let submenu_row = row(9);
    assert!(popup.open_submenu(9, PopupMenuInitialSelection::None));
    let [
        PopupCommand::Open {
            popup: PopupOpen::Menu { request, .. },
        },
    ] = &queue.drain()[..]
    else {
        panic!("the row requests one submenu");
    };
    assert_eq!(
        request.anchor,
        PopupAnchor::Beside(submenu_row.with_inset((SUBMENU_OVERLAP, -MENU_PADDING)))
    );
}

#[test]
fn release_on_a_disabled_row_keeps_its_help_dismissed() {
    let queue = PopupCommandQueue::new();
    let mut popup = menu_with(
        vec![PopupMenuEntry::disabled_action(7, "fixture.action").with_tooltip("fixture.help")],
        200.0,
        Some(FontContext::new(FontMgr::new())),
        LiveAppearance::new(Appearance::Dark).reader(),
        queue.producer(),
    );
    popup.surface.window_id = Some(WindowId::from_raw(46));
    let point = popup.item_rect(0, popup.logical_width as f32).center();
    popup.handle_cursor_moved(point);
    assert!(popup.pending_tooltip_deadline().is_some());
    popup.menu_mouse_input(
        ElementState::Pressed,
        MouseButton::Left,
        Some(Point::default()),
    );
    let release = popup.menu_mouse_input(ElementState::Released, MouseButton::Left, Some(point));
    assert!(!release.should_close() && release.result.is_none());
    assert!(popup.pending_tooltip_deadline().is_none());
    assert!(popup.tooltip.open_target().is_none());
}

#[test]
fn menu_tooltip_open_and_close_use_the_same_explicit_queue() {
    let queue = PopupCommandQueue::new();
    // Explanatory menu help must use the same injected interval as widgets.
    const HELP_DELAY: Duration = Duration::from_millis(650);
    queue.set_tooltip_delay(HELP_DELAY);
    let independent = PopupCommandQueue::new();

    let mut popup = menu_with(
        vec![PopupMenuEntry::action(7, "fixture.action").with_tooltip("fixture.tooltip")],
        200.0,
        Some(FontContext::new(FontMgr::new())),
        LiveAppearance::new(Appearance::Dark).reader(),
        queue.producer(),
    );

    let owner = WindowId::from_raw(46);
    popup.surface.window_id = Some(owner);
    popup.hovered_index = Some(0);
    let now = Instant::now();
    assert!(!popup.sync_tooltip_at(now));
    assert!(queue.drain().is_empty());
    let deadline = popup
        .frame_request()
        .deadline
        .expect("row help waits for its delay");
    assert_eq!(deadline, now + HELP_DELAY);

    assert!(
        !popup
            .handle_update(deadline - Duration::from_nanos(1))
            .redraw_popup
    );

    assert_eq!(popup.frame_request().deadline, Some(deadline));
    assert!(popup.handle_update(deadline).redraw_popup);
    assert!(popup.frame_request().deadline.is_none());
    let source = popup
        .tooltip
        .open_source()
        .cloned()
        .expect("the tooltip was requested");

    assert!(
        !popup.sync_tooltip(),
        "the same tooltip is not requested twice"
    );

    assert!(popup.close_tooltip());
    assert!(!popup.close_tooltip());
    let snapshot = queue.drain();
    assert!(matches!(&snapshot[..], [PopupCommand::Open {
        popup: PopupOpen::Prepared(tooltip)
    }, PopupCommand::Close { source_id }]
        if tooltip.source_matches(&source) && tooltip.owner_window_id() == owner
            && source_id.matches(&source)));
    assert!(independent.drain().is_empty());
    assert!(queue.drain().is_empty());
}

#[test]
fn keyboard_selected_row_opens_its_owned_description_after_the_delay() {
    let queue = PopupCommandQueue::new();
    let mut popup = menu_with(
        vec![
            PopupMenuEntry::action(7, "fixture.action")
                .with_tooltip(String::from("fixture.named.help")),
            PopupMenuEntry::action(8, "fixture.next"),
        ],
        200.0,
        Some(FontContext::new(FontMgr::new())),
        LiveAppearance::new(Appearance::Dark).reader(),
        queue.producer(),
    );
    popup.surface.window_id = Some(WindowId::from_raw(47));

    popup.handle_keyboard_input(&key(NamedKey::Home));
    let deadline = popup
        .frame_request()
        .deadline
        .expect("keyboard selection arms row help");
    assert!(queue.drain().is_empty());
    popup.handle_update(deadline);
    assert!(
        popup
            .tooltip_text(MenuTooltipTarget::Entry(0))
            .unwrap()
            .matches("fixture.named.help")
    );
    assert!(popup.tooltip.open_target() == Some(MenuTooltipTarget::Entry(0)));
    assert!(matches!(&queue.drain()[..], [PopupCommand::Open { .. }]));

    popup.handle_keyboard_input(&key(NamedKey::ArrowDown));
    assert!(matches!(&queue.drain()[..], [PopupCommand::Close { .. }]));
    assert!(popup.frame_request().deadline.is_none());
}

#[test]
fn pending_menu_help_tracks_system_delay_without_restarting_hover() {
    let queue = PopupCommandQueue::new();
    queue.set_tooltip_delay(Duration::from_millis(650));

    let mut popup = menu_with(
        vec![PopupMenuEntry::action(7, "fixture.action").with_tooltip("fixture.tooltip")],
        200.0,
        Some(FontContext::new(FontMgr::new())),
        LiveAppearance::new(Appearance::Dark).reader(),
        queue.producer(),
    );

    popup.surface.window_id = Some(WindowId::from_raw(47));
    popup.hovered_index = Some(0);
    let started = Instant::now();
    assert!(!popup.sync_tooltip_at(started));
    assert!(!popup.sync_tooltip_at(started + Duration::from_millis(50)));

    assert_eq!(
        popup.frame_request().deadline,
        Some(started + Duration::from_millis(650))
    );

    queue.set_tooltip_delay(Duration::from_millis(900));

    assert_eq!(
        popup.frame_request().deadline,
        Some(started + Duration::from_millis(900))
    );

    assert!(
        !popup
            .handle_update(started + Duration::from_millis(650))
            .redraw_popup
    );

    assert_eq!(
        popup.frame_request().deadline,
        Some(started + Duration::from_millis(900))
    );

    queue.set_tooltip_delay(Duration::from_millis(100));

    assert_eq!(
        popup.frame_request().deadline,
        Some(started + Duration::from_millis(100))
    );

    assert!(
        popup
            .handle_update(started + Duration::from_millis(650))
            .redraw_popup
    );

    assert_eq!(popup.frame_request().deadline, None);

    assert!(
        !popup
            .handle_update(started + Duration::from_millis(900))
            .redraw_popup
    );

    assert_eq!(queue.drain().len(), 1, "elapsed help opens exactly once");
}

#[test]
fn expired_menu_producers_clear_children_and_do_not_record_failed_opens() {
    let queue = PopupCommandQueue::new();

    let mut popup = menu_with(
        vec![
            PopupMenuEntry::submenu(
                "fixture.parent",
                [PopupMenuEntry::action(9, "fixture.child")],
            )
            .with_tooltip("fixture.tooltip"),
        ],
        200.0,
        Some(FontContext::new(FontMgr::new())),
        LiveAppearance::new(Appearance::Dark).reader(),
        queue.producer(),
    );

    popup.surface.window_id = Some(WindowId::from_raw(47));
    popup.hovered_index = Some(0);
    assert!(popup.open_submenu(0, PopupMenuInitialSelection::None));
    popup.sync_tooltip();

    assert!(
        popup
            .handle_update(popup.frame_request().deadline.unwrap())
            .redraw_popup
    );

    drop(queue);
    assert!(popup.close_child_popup());
    assert!(popup.close_tooltip());
    assert!(!popup.open_submenu(0, PopupMenuInitialSelection::None));
    assert!(!popup.sync_tooltip());

    assert!(
        !popup
            .handle_update(popup.frame_request().deadline.unwrap())
            .redraw_popup
    );

    assert!(popup.frame_request().deadline.is_none());
    assert!(popup.submenu.is_none());
    assert!(popup.open_submenu_index().is_none());
    assert!(popup.tooltip.open_source().is_none());
    assert!(popup.tooltip.open_target().is_none());
}

#[test]
fn delayed_menu_help_restarts_for_new_targets_and_cancels_when_leaving() {
    let queue = PopupCommandQueue::new();

    let mut popup = menu_with(
        vec![
            PopupMenuEntry::action(1, "fixture.first").with_tooltip("fixture.help.first"),
            PopupMenuEntry::action(2, "fixture.second").with_tooltip("fixture.help.second"),
        ],
        200.0,
        Some(FontContext::new(FontMgr::new())),
        LiveAppearance::new(Appearance::Dark).reader(),
        queue.producer(),
    );

    popup.surface.window_id = Some(WindowId::from_raw(48));
    let first = popup.item_rect(0, 200.0).center();
    let second = popup.item_rect(1, 200.0).center();
    popup.handle_cursor_moved(first);
    let old_deadline = popup.frame_request().deadline.unwrap();
    popup.handle_cursor_moved(second);
    let new_deadline = popup.frame_request().deadline.unwrap();
    assert!(new_deadline >= old_deadline);
    assert!(queue.drain().is_empty());
    assert!(popup.handle_update(new_deadline).redraw_popup);
    assert!(matches!(&queue.drain()[..], [PopupCommand::Open {
        popup: PopupOpen::Prepared(tooltip)
    }] if tooltip.source_matches(popup.tooltip.open_source().unwrap())));
    assert!(popup.tooltip.open_target() == Some(MenuTooltipTarget::Entry(1)));
    assert!(popup.frame_request().deadline.is_none());

    popup.handle_cursor_left();
    assert!(matches!(&queue.drain()[..], [PopupCommand::Close { .. }]));

    for leave in 0..3 {
        popup.handle_cursor_moved(first);
        assert!(popup.frame_request().deadline.is_some());

        match leave {
            0 => {
                popup.handle_cursor_left();
            }
            1 => {
                popup.handle_focused(false);
            }
            _ => {
                popup.handle_cursor_moved(Point::new(-1.0, -1.0));
            }
        }

        assert!(popup.frame_request().deadline.is_none());
        assert!(queue.drain().is_empty());
    }

    // A row whose help is empty arms no delay.
    let mut empty = menu_with(
        vec![PopupMenuEntry::action(1, "fixture.empty").with_tooltip("")],
        200.0,
        Some(FontContext::new(FontMgr::new())),
        LiveAppearance::new(Appearance::Dark).reader(),
        queue.producer(),
    );
    empty.surface.window_id = Some(WindowId::from_raw(48));
    empty.handle_cursor_moved(first);
    assert!(empty.frame_request().deadline.is_none());
}

/// A 200 wide menu whose first and third rows open submenus of five rows,
/// 172 tall, with its first submenu open from a pointer at its row's center.
#[track_caller]
fn aiming_menu(queue: &PopupCommandQueue) -> (MenuPopup, [Point; 3]) {
    let appearance = LiveAppearance::new(Appearance::Dark);
    let child = || (0..5).map(|id| PopupMenuEntry::action(id, "fixture.child"));
    let mut parent = menu_with(
        vec![
            PopupMenuEntry::submenu("fixture.first", child()),
            PopupMenuEntry::action(7, "fixture.second"),
            PopupMenuEntry::submenu("fixture.third", child()),
        ],
        200.0,
        None,
        appearance.reader(),
        queue.producer(),
    );
    parent.surface.window_id = Some(WindowId::from_raw(44));
    let rows = [0, 1, 2].map(|index| parent.item_rect(index, 200.0).center());

    parent.handle_cursor_moved(rows[0]);
    assert!(matches!(&queue.drain()[..], [PopupCommand::Open { .. }]));
    assert_eq!(parent.open_submenu_index(), Some(0));
    (parent, rows)
}

#[test]
fn a_pointer_heading_for_the_submenu_across_other_rows_keeps_it() {
    let queue = PopupCommandQueue::new();
    let (mut parent, rows) = aiming_menu(&queue);

    // Diagonally down toward the submenu's lower rows, across the second
    // row: the submenu stays, nothing is requested.
    parent.handle_cursor_moved(Point::new(rows[0].x + 50.0, rows[1].y));
    assert_eq!(parent.hovered_index, Some(1));
    assert!(queue.drain().is_empty());
    assert_eq!(parent.open_submenu_index(), Some(0));

    // Reaching it keeps it, with its row highlighted again.
    parent.handle_cursor_left();
    assert_eq!(parent.hovered_index, Some(0));
    assert!(parent.frame_request().deadline.is_none());
    assert!(queue.drain().is_empty());
    assert_eq!(parent.open_submenu_index(), Some(0));
}

#[test]
fn clicking_another_submenu_row_on_the_way_drops_the_replaced_submenus_aim() {
    let queue = PopupCommandQueue::new();
    let (mut parent, rows) = aiming_menu(&queue);

    // How far right of the first row's center the pointer lands on the
    // third row, in logical pixels: far enough to stay inside the first
    // submenu's safe triangle two rows down.
    const TOWARD_SUBMENU: f32 = 60.0;

    // Diagonally down onto the third row, still heading for the first
    // row's submenu: the pointer aims for it, and its switch is scheduled.
    let third = Point::new(rows[0].x + TOWARD_SUBMENU, rows[2].y);
    parent.handle_cursor_moved(third);
    assert_eq!(parent.hovered_index, Some(2));
    assert!(queue.drain().is_empty());
    assert!(parent.frame_request().deadline.is_some());

    // Clicking the third row opens its own submenu instead. The aim was
    // for the submenu it replaced, so nothing is left to switch to.
    parent.menu_mouse_input(ElementState::Pressed, MouseButton::Left, Some(third));
    parent.menu_mouse_input(ElementState::Released, MouseButton::Left, Some(third));
    assert!(matches!(&queue.drain()[..], [PopupCommand::Open { .. }]));
    assert_eq!(parent.open_submenu_index(), Some(2));
    assert!(parent.frame_request().deadline.is_none());
}

#[test]
fn a_diagonal_of_pixel_steps_keeps_the_submenu() {
    let queue = PopupCommandQueue::new();
    let (mut parent, rows) = aiming_menu(&queue);

    // A mouse reports a slow diagonal as single pixels right and down. Each
    // step straight down, measured on its own, points along the menu, so
    // the triangle's corner stays where the pointer left the row.
    let mut position = rows[0];
    while position.y < rows[1].y {
        position.x += 1.0;
        parent.handle_cursor_moved(position);
        position.y += 1.0;
        parent.handle_cursor_moved(position);
    }

    assert_eq!(parent.hovered_index, Some(1));
    assert!(queue.drain().is_empty());
    assert_eq!(parent.open_submenu_index(), Some(0));
}

#[test]
fn moving_along_the_menu_switches_at_once() {
    let queue = PopupCommandQueue::new();
    let (mut parent, rows) = aiming_menu(&queue);

    // Straight down is away from the submenu's edge, so the next row takes
    // over without waiting.
    parent.handle_cursor_moved(rows[1]);
    assert!(matches!(&queue.drain()[..], [PopupCommand::Close { .. }]));
    assert_eq!(parent.open_submenu_index(), None);

    parent.handle_cursor_moved(rows[2]);
    assert!(matches!(&queue.drain()[..], [PopupCommand::Open { .. }]));
    assert_eq!(parent.open_submenu_index(), Some(2));
}

#[test]
fn a_mostly_downward_move_switches_at_once_even_drifting_toward_the_submenu() {
    let queue = PopupCommandQueue::new();
    let (mut parent, rows) = aiming_menu(&queue);

    // Down to the next row with a little drift toward the submenu, as a hand
    // moving down a menu does: no waiting for a submenu it is not after.
    parent.handle_cursor_moved(Point::new(rows[0].x + 14.0, rows[1].y));
    assert!(matches!(&queue.drain()[..], [PopupCommand::Close { .. }]));
    assert_eq!(parent.open_submenu_index(), None);
    assert!(parent.frame_request().deadline.is_none());
}

#[test]
fn the_steepest_path_that_counts_is_the_one_to_a_tall_submenus_far_corner() {
    let queue = PopupCommandQueue::new();
    let (mut parent, rows) = aiming_menu(&queue);
    // A tall submenu, such as many comparisons, reaching far below the menu.
    let child = parent
        .submenu
        .as_ref()
        .expect("the open submenu has a place")
        .rect;
    parent.submenu.as_mut().expect("a submenu is open").rect =
        Rect::from_xywh(child.left, child.top, child.width(), 1000.0);

    // Steeply down toward its lower rows: the same move that switches for a
    // short submenu keeps a tall one.
    parent.handle_cursor_moved(Point::new(rows[0].x + 14.0, rows[1].y));
    assert!(queue.drain().is_empty());
    assert_eq!(parent.open_submenu_index(), Some(0));
}

#[test]
fn a_pointer_stopping_on_its_way_lets_its_row_take_over_after_40_ms_idle() {
    let queue = PopupCommandQueue::new();
    let (mut parent, rows) = aiming_menu(&queue);

    let first = Point::new(rows[0].x + 50.0, rows[1].y);
    parent.handle_cursor_moved(first);
    let moved = parent
        .submenu
        .as_ref()
        .and_then(|submenu| submenu.aim)
        .expect("the diagonal arms pointer aim")
        .moved;
    let idle_timeout = Duration::from_millis(40);
    assert_eq!(parent.frame_request().deadline, Some(moved + idle_timeout));

    // A second sample on the same row, about one 30 Hz update later,
    // renews the full grace period. Drive the clock without sleeping.
    let next_move = moved + Duration::from_millis(34);
    parent.sync_hover_submenu_at(next_move, Some((first, Point::new(first.x + 4.0, first.y))));
    let deadline = next_move + idle_timeout;
    assert_eq!(parent.frame_request().deadline, Some(deadline));
    parent.handle_update(moved + idle_timeout);
    assert!(queue.drain().is_empty());

    parent.handle_update(deadline - Duration::from_millis(1));
    assert!(queue.drain().is_empty());

    parent.handle_update(deadline);
    assert!(matches!(&queue.drain()[..], [PopupCommand::Close { .. }]));
    assert_eq!(parent.open_submenu_index(), None);
    assert!(parent.frame_request().deadline.is_none());
}

#[test]
fn the_triangle_follows_a_submenu_that_opened_on_the_left() {
    let queue = PopupCommandQueue::new();
    let (mut parent, rows) = aiming_menu(&queue);
    // The backend flipped the submenu to the menu's left.
    let child = parent
        .submenu
        .as_ref()
        .expect("the open submenu has a place")
        .rect;
    parent.submenu.as_mut().expect("a submenu is open").rect = Rect::from_xywh(
        SUBMENU_OVERLAP - child.width(),
        child.top,
        child.width(),
        child.height(),
    );

    // Down and right is now away from it.
    parent.handle_cursor_moved(Point::new(rows[0].x + 50.0, rows[1].y));
    assert!(matches!(&queue.drain()[..], [PopupCommand::Close { .. }]));

    // Down and left heads for it.
    let (mut parent, rows) = aiming_menu(&queue);
    parent.submenu.as_mut().expect("a submenu is open").rect = Rect::from_xywh(
        SUBMENU_OVERLAP - child.width(),
        child.top,
        child.width(),
        child.height(),
    );
    parent.handle_cursor_moved(Point::new(rows[0].x - 50.0, rows[1].y));
    assert!(queue.drain().is_empty());
    assert_eq!(parent.open_submenu_index(), Some(0));
}

#[test]
fn a_triangle_contains_its_inside_and_edges_only() {
    let corners = [
        Point::new(0.0, 0.0),
        Point::new(10.0, -10.0),
        Point::new(10.0, 10.0),
    ];

    for (point, inside) in [
        (Point::new(5.0, 0.0), true),
        (Point::new(5.0, 5.0), true),
        (Point::new(0.0, 0.0), true),
        (Point::new(5.0, 6.0), false),
        (Point::new(-1.0, 0.0), false),
        (Point::new(11.0, 0.0), false),
    ] {
        assert_eq!(triangle_contains(corners, point), inside, "{point:?}");
    }
}

#[test]
fn a_degenerate_triangle_does_not_keep_a_flipped_submenu_open() {
    assert!(!triangle_contains(
        [
            Point::new(8.0, 22.0),
            Point::new(8.0, -171.0),
            Point::new(8.0, 1.0)
        ],
        Point::new(8.0, 54.0),
    ));

    let queue = PopupCommandQueue::new();
    let (mut parent, _) = aiming_menu(&queue);
    parent.submenu.as_mut().expect("a submenu is open").rect =
        Rect::from_xywh(-192.0, -171.0, 200.0, 172.0);
    parent.handle_cursor_moved(Point::new(6.0, 22.0));
    parent.handle_cursor_moved(Point::new(8.0, 54.0));
    assert!(parent.submenu.is_none());
    assert!(parent.frame_request().deadline.is_none());
}

#[test]
fn closing_a_child_cancels_a_pending_pointer_transition() {
    let queue = PopupCommandQueue::new();
    let (mut parent, rows) = aiming_menu(&queue);
    parent.handle_cursor_moved(Point::new(rows[0].x + 50.0, rows[1].y));
    let deadline = parent
        .frame_request()
        .deadline
        .expect("the diagonal move arms aim");
    parent.forget_child();
    assert!(parent.submenu.is_none());
    assert!(parent.frame_request().deadline.is_none());
    assert!(!parent.handle_update(deadline).redraw_popup);
    assert!(queue.drain().is_empty());
}

#[test]
fn a_flipped_child_uses_parent_units_even_when_its_own_scale_is_doubled() {
    // A 200%-scale child is 400x344 physical pixels; the parent is at 100%.
    let bounds = child_bounds(
        PhysicalPosition::new(300, 200),
        PhysicalPosition::new(-92, 29),
        PhysicalSize::new(400, 344),
        1.0,
    );
    assert_eq!(bounds, Rect::from_xywh(-392.0, -171.0, 400.0, 344.0));
    assert_eq!(
        child_bounds(
            PhysicalPosition::new(300, 200),
            PhysicalPosition::new(-92, 29),
            PhysicalSize::new(400, 344),
            2.0
        ),
        Rect::from_xywh(-196.0, -85.5, 200.0, 172.0)
    );
}

#[test]
fn compositor_relative_positions_keep_a_flipped_child_in_parent_logical_units() {
    assert_eq!(
        relative_child_bounds(
            LogicalPosition::new(-192.0, -171.0),
            PhysicalSize::new(400, 344),
            2.0
        ),
        Rect::from_xywh(-192.0, -171.0, 200.0, 172.0)
    );
}

#[test]
fn a_side_taskbar_caps_submenus_to_the_usable_width_and_height() {
    let queue = PopupCommandQueue::new();
    let appearance = LiveAppearance::new(Appearance::Dark);
    let mut parent = menu(
        Some(FontContext::new(FontMgr::new())),
        appearance.reader(),
        queue.producer(),
    );
    parent.surface.scale_factor = 2.0;
    parent.surface.monitor_bounds = Some(ScreenBounds {
        left: 80,
        top: 40,
        right: 800,
        bottom: 1080,
    });
    let entries = [PopupMenuEntry::action(9, "fixture.long".repeat(100))];
    assert_eq!(parent.measured_width(&entries), 360.0);
    assert_eq!(
        parent.child_height_limit(),
        Some(menu_height_limit(1040, 2.0))
    );
    let mut child = menu(None, appearance.reader(), queue.producer());
    child.inherit_placement(&parent);
    assert_eq!(
        child.child_height_limit(),
        Some(menu_height_limit(1040, 1.0))
    );
}

/// The width the parent requests for a submenu holding `label`, measured with
/// real fonts.
#[track_caller]
fn submenu_width_for(label: &str) -> f64 {
    let queue = PopupCommandQueue::new();
    let appearance = LiveAppearance::new(Appearance::Dark);
    let mut parent = menu_with(
        vec![PopupMenuEntry::submenu(
            "fixture.parent",
            [PopupMenuEntry::action(9, label)],
        )],
        200.0,
        Some(FontContext::new(FontMgr::new())),
        appearance.reader(),
        queue.producer(),
    );
    parent.surface.window_id = Some(WindowId::from_raw(44));
    assert!(parent.open_submenu(0, PopupMenuInitialSelection::None));

    let [
        PopupCommand::Open {
            popup: PopupOpen::Menu { request, .. },
        },
    ] = &queue.drain()[..]
    else {
        panic!("the parent requests one submenu");
    };
    request.logical_width
}

#[test]
fn a_submenu_widens_to_fit_its_longest_label_up_to_a_limit() {
    // The parent's width is the minimum, so stacked menus line up.
    assert_eq!(submenu_width_for("fixture.short"), 200.0);

    // A label longer than the parent's row gets a row it fits on, so it is
    // neither wrapped nor cut short.
    let long = "The Legend of Zelda: The Wind Waker - Any% (Tuner)";
    let fonts = FontContext::new(FontMgr::new());
    let entry = PopupMenuEntry::action(9, long);
    let needed = f64::from(label_width(&fonts, long, LABEL_FONT_SIZE) + label_inset(&entry, false));
    assert!(
        needed > 200.0,
        "the fixture label needs more than the parent's width"
    );
    let width = submenu_width_for(long);
    assert!(
        width >= needed && width < needed + 1.0,
        "{width} for {needed}"
    );

    // Beyond the limit the label ends in an ellipsis instead.
    assert_eq!(submenu_width_for(&long.repeat(10)), MAX_SUBMENU_WIDTH);
}

#[test]
fn a_submenu_is_never_wider_than_its_monitor() {
    let queue = PopupCommandQueue::new();
    let appearance = LiveAppearance::new(Appearance::Dark);
    let fonts = FontContext::new(FontMgr::new());
    let long = "The Legend of Zelda: The Wind Waker - Any% (Tuner)".repeat(10);
    let mut parent = menu_with(
        vec![PopupMenuEntry::submenu(
            "fixture.parent",
            [PopupMenuEntry::action(9, &long)],
        )],
        200.0,
        Some(fonts),
        appearance.reader(),
        queue.producer(),
    );
    let PopupMenuEntry::Submenu { entries, .. } = parent.rows.entries()[0].clone() else {
        unreachable!("the fixture row is a submenu");
    };

    // An 800 pixel wide monitor at 200 % is 400 logical pixels wide.
    parent.surface.scale_factor = 2.0;
    parent.surface.monitor_bounds = Some(ScreenBounds {
        left: 0,
        top: 0,
        right: 800,
        bottom: 600,
    });
    assert_eq!(parent.measured_width(&entries), 400.0);

    // A monitor narrower than the menu itself leaves it the menu's width.
    parent.surface.monitor_bounds = Some(ScreenBounds {
        left: 0,
        top: 0,
        right: 300,
        bottom: 600,
    });
    assert_eq!(parent.measured_width(&entries), 200.0);
}

#[test]
fn enlarged_root_menu_uses_label_width_up_to_the_monitor_work_area() {
    let fonts = FontContext::new(FontMgr::new());
    let queue = PopupCommandQueue::new();
    let appearance = Appearance::Dark.with_text_scale(theme::TextScale::new(2.25).unwrap());
    let mut root = menu_with(
        vec![PopupMenuEntry::action(
            9,
            "Lange Beschriftung mit mehreren Wörtern",
        )],
        200.0,
        Some(fonts.clone()),
        LiveAppearance::new(appearance).reader(),
        queue.producer(),
    );
    let requested = root.logical_width;
    root.surface.scale_factor = 2.0;
    root.surface.monitor_bounds = Some(ScreenBounds {
        left: 0,
        top: 0,
        right: 800,
        bottom: 600,
    });
    root.prepare(&fonts).unwrap();
    assert!(root.logical_size().width > requested);
    assert_eq!(root.logical_size().width, 400.0);
}
