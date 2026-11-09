//! Explicit menu tooltip font inputs and logical/desktop placement contracts.
//!
//! These tests shape embedded text but create no native popup or owner. Font
//! absence is explicit and cannot be filled by another runtime's manager. Synthetic
//! owner IDs never reach native APIs; descendant effects use owned fixture queues.

use crate::{
    FontContext,
    graphics::text::FontMgr,
    popup_runtime::{
        PopupCommandProducer,
        commands::{PopupCommand, PopupCommandQueue, PopupOpen},
        content::PopupContent,
        menu::{
            children::*,
            tests::{grid_menu, key},
        },
    },
    theme::{Appearance, AppearanceHandle, LiveAppearance},
    widgets,
};
use std::time::Duration;
use winit::{keyboard::NamedKey, window::WindowId};

#[test]
fn menu_help_uses_centered_shared_geometry_and_scales_its_screen_offset() {
    let queue = PopupCommandQueue::new();
    let mut popup = grid_menu(&queue, &[true, true, true], 3);
    popup.fonts = Some(FontContext::new(FontMgr::new()));
    popup.screen_position = PhysicalPosition::new(-800, 150);
    popup.scale_factor = 1.25;
    let target = MenuTooltipTarget::GridButton(0, 0);
    let (_, request) = popup
        .tooltip_request(target, "fixture.help wider than its action button")
        .unwrap();
    let widgets::PopupMenuEntry::ButtonGrid { columns, buttons } = &popup.request.entries[0] else {
        panic!("the fixture starts with a grid");
    };
    let rect = action_grid_button_rects(
        popup.item_rect(0, popup.request.logical_width as f32),
        *columns,
        buttons,
    )[0];

    assert!(
        (f64::from(request.logical_position.x) + request.logical_width * 0.5
            - f64::from(rect.center_x()))
        .abs()
            < 0.001
    );

    assert!(request.logical_position.x < 0.0);

    assert_eq!(
        request.screen_position,
        PhysicalPosition::new(
            popup.screen_position.x
                + (f64::from(request.logical_position.x) * popup.scale_factor).round() as i32,
            popup.screen_position.y
                + (f64::from(request.logical_position.y) * popup.scale_factor).round() as i32,
        )
    );
}

#[test]
fn keyboard_grid_tooltips_follow_focus_and_do_not_reopen_at_a_clamped_edge() {
    let queue = PopupCommandQueue::new();
    let mut popup = grid_menu(&queue, &[true, false, true], 3);
    popup.fonts = Some(FontContext::new(FontMgr::new()));
    popup.handle_keyboard_input(&key(NamedKey::Home));
    assert!(popup.open_tooltip_target == Some(MenuTooltipTarget::GridButton(0, 0)));
    let first = popup
        .tooltip_source_id
        .clone()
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
                .tooltip_source_id
                .as_ref()
                .is_some_and(|source| source.matches(&first))
        );

        assert!(
            queue.drain().is_empty(),
            "unchanged focus must retain its tooltip window"
        );
    }

    popup.handle_keyboard_input(&key(NamedKey::ArrowRight));
    assert!(popup.open_tooltip_target == Some(MenuTooltipTarget::GridButton(0, 2)));

    assert!(
        matches!(&queue.drain()[..], [PopupCommand::Close { source_id }, PopupCommand::Open {
        popup: PopupOpen::Prepared(tooltip)
    }] if source_id.matches(&first) && !tooltip.source_matches(&first))
    );

    popup.handle_keyboard_input(&key(NamedKey::ArrowDown));
    assert!(matches!(&queue.drain()[..], [PopupCommand::Close { .. }]));
    assert!(popup.open_tooltip_target.is_none() && popup.tooltip_source_id.is_none());
}

fn menu(
    fonts: Option<FontContext>,
    appearance: AppearanceHandle,
    producer: PopupCommandProducer,
) -> MenuPopup {
    let entries = vec![PopupMenuEntry::action(7, "fixture.action")];
    MenuPopup::new(
        PopupMenuPopupRequest {
            entries,
            logical_position: Point::new(5.0, 6.0),
            screen_position: PhysicalPosition::new(-200, 350),
            logical_width: 200.0,
            native_owner: None,
            is_submenu: false,
            initial_selection: widgets::PopupMenuInitialSelection::None,
        },
        fonts,
        appearance,
        producer,
    )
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
        let row = menu.item_rect(0, menu.request.logical_width as f32);

        assert!(
            (f64::from(request.logical_position.x) + request.logical_width * 0.5
                - f64::from(row.center_x()))
            .abs()
                < 0.001
        );

        assert_eq!(
            request.logical_position.y,
            row.bottom + request.style.offset_y
        );

        assert_eq!(
            request.screen_position,
            PhysicalPosition::new(
                menu.screen_position.x + request.logical_position.x.round() as i32,
                menu.screen_position.y + request.logical_position.y.round() as i32,
            )
        );

        assert!(request.native_owner.is_none());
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
        original.logical_position,
        original.screen_position,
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
                request.logical_position,
                request.screen_position,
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
    let mut parent = menu(None, appearance.reader(), queue.producer());
    parent.request.entries = vec![PopupMenuEntry::submenu(
        "fixture.parent",
        [PopupMenuEntry::submenu(
            "fixture.child",
            [PopupMenuEntry::action(9, "fixture.grandchild")],
        )],
    )];
    // These IDs distinguish parent/child requests without creating native windows.
    let parent_owner = WindowId::from_raw(44);
    let child_owner = WindowId::from_raw(45);
    parent.window_id = Some(parent_owner);
    assert!(parent.open_submenu(0, PopupMenuInitialSelection::None));
    let source = parent
        .child_source_id
        .clone()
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
    assert!(request.is_submenu);
    assert_eq!(request.logical_width, parent.request.logical_width);
    assert!(request.entries == parent.submenu_entries(0).expect("the row is a submenu").0);
    let mut child = MenuPopup::new(*request, None, appearance.reader(), producer);
    drop(parent);
    child.window_id = Some(child_owner);
    assert!(child.open_submenu(0, PopupMenuInitialSelection::None));
    assert!(matches!(&queue.drain()[..], [PopupCommand::Open {
        popup: PopupOpen::Menu { owner_window_id, request, .. }
    }] if *owner_window_id == child_owner && request.is_submenu));
    assert!(independent.drain().is_empty());
    assert!(queue.drain().is_empty());
}

#[test]
fn menu_tooltip_open_and_close_use_the_same_explicit_queue() {
    let queue = PopupCommandQueue::new();
    // Explanatory menu help must use the same injected interval as widgets.
    const HELP_DELAY: Duration = Duration::from_millis(650);
    queue.set_tooltip_delay(HELP_DELAY);
    let independent = PopupCommandQueue::new();

    let mut popup = menu(
        Some(FontContext::new(FontMgr::new())),
        LiveAppearance::new(Appearance::Dark).reader(),
        queue.producer(),
    );

    popup.request.entries[0] =
        PopupMenuEntry::action(7, "fixture.action").with_tooltip("fixture.tooltip");
    let owner = WindowId::from_raw(46);
    popup.window_id = Some(owner);
    popup.hovered_index = Some(0);
    let now = Instant::now();
    assert!(!popup.sync_tooltip_at(now));
    assert!(queue.drain().is_empty());
    let deadline = popup
        .next_update_at()
        .expect("row help waits for its delay");
    assert_eq!(deadline, now + HELP_DELAY);

    assert!(
        !popup
            .handle_update(deadline - Duration::from_nanos(1))
            .redraw_popup
    );

    assert_eq!(popup.next_update_at(), Some(deadline));
    assert!(popup.handle_update(deadline).redraw_popup);
    assert!(popup.next_update_at().is_none());
    let source = popup
        .tooltip_source_id
        .clone()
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
fn pending_menu_help_tracks_system_delay_without_restarting_hover() {
    let queue = PopupCommandQueue::new();
    queue.set_tooltip_delay(Duration::from_millis(650));

    let mut popup = menu(
        Some(FontContext::new(FontMgr::new())),
        LiveAppearance::new(Appearance::Dark).reader(),
        queue.producer(),
    );

    popup.request.entries[0] =
        PopupMenuEntry::action(7, "fixture.action").with_tooltip("fixture.tooltip");
    popup.window_id = Some(WindowId::from_raw(47));
    popup.hovered_index = Some(0);
    let started = Instant::now();
    assert!(!popup.sync_tooltip_at(started));
    assert!(!popup.sync_tooltip_at(started + Duration::from_millis(50)));

    assert_eq!(
        popup.next_update_at(),
        Some(started + Duration::from_millis(650))
    );

    queue.set_tooltip_delay(Duration::from_millis(900));

    assert_eq!(
        popup.next_update_at(),
        Some(started + Duration::from_millis(900))
    );

    assert!(
        !popup
            .handle_update(started + Duration::from_millis(650))
            .redraw_popup
    );

    assert_eq!(
        popup.next_update_at(),
        Some(started + Duration::from_millis(900))
    );

    queue.set_tooltip_delay(Duration::from_millis(100));

    assert_eq!(
        popup.next_update_at(),
        Some(started + Duration::from_millis(100))
    );

    assert!(
        popup
            .handle_update(started + Duration::from_millis(650))
            .redraw_popup
    );

    assert_eq!(popup.next_update_at(), None);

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

    let mut popup = menu(
        Some(FontContext::new(FontMgr::new())),
        LiveAppearance::new(Appearance::Dark).reader(),
        queue.producer(),
    );

    popup.request.entries[0] = PopupMenuEntry::submenu(
        "fixture.parent",
        [PopupMenuEntry::action(9, "fixture.child")],
    )
    .with_tooltip("fixture.tooltip");
    popup.window_id = Some(WindowId::from_raw(47));
    popup.hovered_index = Some(0);
    assert!(popup.open_submenu(0, PopupMenuInitialSelection::None));
    popup.sync_tooltip();

    assert!(
        popup
            .handle_update(popup.next_update_at().unwrap())
            .redraw_popup
    );

    drop(queue);
    assert!(popup.close_child_popup());
    assert!(popup.close_tooltip());
    assert!(!popup.open_submenu(0, PopupMenuInitialSelection::None));
    assert!(!popup.sync_tooltip());

    assert!(
        !popup
            .handle_update(popup.next_update_at().unwrap())
            .redraw_popup
    );

    assert!(popup.next_update_at().is_none());
    assert!(popup.child_source_id.is_none());
    assert!(popup.open_submenu_index.is_none());
    assert!(popup.tooltip_source_id.is_none());
    assert!(popup.open_tooltip_target.is_none());
}

#[test]
fn delayed_menu_help_restarts_for_new_targets_and_cancels_when_leaving() {
    let queue = PopupCommandQueue::new();

    let mut popup = menu(
        Some(FontContext::new(FontMgr::new())),
        LiveAppearance::new(Appearance::Dark).reader(),
        queue.producer(),
    );

    popup.window_id = Some(WindowId::from_raw(48));
    popup.request.entries = vec![
        PopupMenuEntry::action(1, "fixture.first").with_tooltip("fixture.help.first"),
        PopupMenuEntry::action(2, "fixture.second").with_tooltip("fixture.help.second"),
    ];
    let first = popup.item_rect(0, 200.0).center();
    let second = popup.item_rect(1, 200.0).center();
    popup.handle_cursor_moved(first);
    let old_deadline = popup.next_update_at().unwrap();
    popup.handle_cursor_moved(second);
    let new_deadline = popup.next_update_at().unwrap();
    assert!(new_deadline >= old_deadline);
    assert!(queue.drain().is_empty());
    assert!(popup.handle_update(new_deadline).redraw_popup);
    assert!(matches!(&queue.drain()[..], [PopupCommand::Open {
        popup: PopupOpen::Prepared(tooltip)
    }] if tooltip.source_matches(popup.tooltip_source_id.as_ref().unwrap())));
    assert!(popup.open_tooltip_target == Some(MenuTooltipTarget::Entry(1)));
    assert!(popup.next_update_at().is_none());

    popup.handle_cursor_left();
    assert!(matches!(&queue.drain()[..], [PopupCommand::Close { .. }]));

    for leave in 0..3 {
        popup.handle_cursor_moved(first);
        assert!(popup.next_update_at().is_some());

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

        assert!(popup.next_update_at().is_none());
        assert!(queue.drain().is_empty());
    }

    popup.request.entries[0] = PopupMenuEntry::action(1, "fixture.empty").with_tooltip("");
    popup.handle_cursor_moved(first);
    assert!(popup.next_update_at().is_none());
}
