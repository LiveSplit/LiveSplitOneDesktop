//! Deferred request data/order and font resolution without native windows.
//!
//! Synthetic owner IDs are identity-only tokens and never reach native APIs.
//! Each test uses its own UI-thread queue and consumes its complete snapshot.

use super::*;
use crate::widgets::{DropdownHandle, PopupMenuEntry, PopupMenuHandle, TooltipPopupRequest};
use skia_safe::Point;
use winit::dpi::PhysicalPosition;

#[test]
fn typed_and_prepared_opens_preserve_fifo_identity_and_captured_data() {
    assert!(drain_popup_commands().is_empty());
    // IDs and dimensions distinguish requests without creating native owners.
    let owner = WindowId::from_raw(41);
    let other_owner = WindowId::from_raw(42);
    let dropdown_source = PopupSourceId::new();
    let menu_source = PopupSourceId::new();
    let tooltip_source = PopupSourceId::new();
    let handle = DropdownHandle::new(["fixture.original"], Some(0));
    request_dropdown_open(
        dropdown_source.clone(),
        owner,
        DropdownPopupRequest {
            handle: handle.clone(),
            style: crate::theme::Appearance::Dark.dropdown_style(),
            items: handle.items(),
            selected: handle.selected_index(),
            logical_position: Point::new(2.0, 3.0),
            screen_position: PhysicalPosition::new(20, 30),
            logical_width: 160.0,
            native_owner: None,
        },
    );
    request_popup_close(&dropdown_source);
    let menu = PopupMenuHandle::new([PopupMenuEntry::action(7, "fixture.menu")]);
    request_menu_open(
        menu_source.clone(),
        other_owner,
        PopupMenuPopupRequest {
            handle: menu.clone(),
            entries: menu.entries(),
            logical_position: Point::new(4.0, 5.0),
            screen_position: PhysicalPosition::new(40, 50),
            logical_width: 180.0,
            native_owner: None,
            is_submenu: true,
        },
    );
    request_popup_open(PopupWindow::tooltip(
        tooltip_source.clone(),
        owner,
        TooltipPopupRequest {
            text: String::from("fixture.tooltip"),
            style: crate::theme::Appearance::Dark.tooltip_style(),
            logical_position: Point::new(6.0, 7.0),
            screen_position: PhysicalPosition::new(60, 70),
            logical_width: 80.0,
            logical_height: 24.0,
            native_owner: None,
        },
    ));

    // Models may change after publication; request content remains the snapshot
    // captured by the producer, while shared result handles retain their identity.
    handle.set_items(["fixture.replacement"]);
    menu.set_entries(Vec::new());
    let snapshot = drain_popup_commands();
    assert_eq!(snapshot.len(), 4);
    match &snapshot[0] {
        PopupCommand::Open {
            popup:
                PopupOpen::Dropdown {
                    source_id,
                    owner_window_id,
                    request,
                },
        } => {
            assert!(source_id.matches(&dropdown_source));
            assert_eq!(*owner_window_id, owner);
            assert_eq!(request.items, ["fixture.original"]);
            assert_eq!(request.selected, Some(0));
            assert_eq!(request.logical_position, Point::new(2.0, 3.0));
            assert_eq!(request.screen_position, PhysicalPosition::new(20, 30));
            assert_eq!(request.logical_width, 160.0);
        }
        _ => panic!("the first queued fixture is a dropdown open"),
    }
    assert!(
        matches!(&snapshot[1], PopupCommand::Close { source_id } if source_id.matches(&dropdown_source))
    );
    match &snapshot[2] {
        PopupCommand::Open {
            popup:
                PopupOpen::Menu {
                    source_id,
                    owner_window_id,
                    request,
                },
        } => {
            assert!(source_id.matches(&menu_source));
            assert_eq!(*owner_window_id, other_owner);
            assert!(request.is_submenu);
            assert!(
                matches!(&request.entries[..], [PopupMenuEntry::Action { id: 7, label, .. }] if label == "fixture.menu")
            );
            assert_eq!(request.logical_position, Point::new(4.0, 5.0));
            assert_eq!(request.screen_position, PhysicalPosition::new(40, 50));
            assert_eq!(request.logical_width, 180.0);
        }
        _ => panic!("the third queued fixture is a submenu open"),
    }
    assert!(matches!(
        &snapshot[3],
        PopupCommand::Open {
            popup: PopupOpen::Prepared(_)
        }
    ));

    let fonts = FontContext::new(skia_safe::FontMgr::new());
    let appearance = crate::theme::LiveAppearance::new(crate::theme::Appearance::Dark).reader();
    let expected = [
        Some((&dropdown_source, owner)),
        None,
        Some((&menu_source, other_owner)),
        Some((&tooltip_source, owner)),
    ];
    for (command, expected) in snapshot.into_iter().zip(expected) {
        if let PopupCommand::Open { popup } = command {
            let popup = popup.into_popup(&fonts, &appearance);
            let (source, owner) =
                expected.expect("each fixture open has an expected source and owner");
            assert!(popup.source_matches(source));
            assert_eq!(popup.owner_window_id(), owner);
        } else {
            assert!(expected.is_none());
        }
    }
    assert!(drain_popup_commands().is_empty());
}

#[test]
fn draining_detaches_the_snapshot_before_followup_publication() {
    assert!(drain_popup_commands().is_empty());
    let first = PopupSourceId::new();
    let later = PopupSourceId::new();
    request_popup_close(&first);
    let snapshot = drain_popup_commands();
    request_popup_close(&later);
    assert!(
        matches!(&snapshot[..], [PopupCommand::Close { source_id }] if source_id.matches(&first))
    );
    assert!(
        matches!(&drain_popup_commands()[..], [PopupCommand::Close { source_id }] if source_id.matches(&later))
    );
    assert!(drain_popup_commands().is_empty());
}
