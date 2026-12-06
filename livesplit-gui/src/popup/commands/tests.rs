//! Deferred request data/order and font resolution without native windows.
//!
//! Synthetic owner IDs are identity-only tokens and never reach native APIs.
//! Each test uses its own UI-thread queue and consumes its complete snapshot.
//! Owned-queue cases also exercise producer expiry without retaining a runtime,
//! while typed publication cases retain FIFO and payload coverage.

use crate::{
    appearance::theme::{Appearance, LiveAppearance},
    graphics::{Point, Rect, text::FontMgr},
    host::window::anchor::PopupAnchor,
    popup::commands::*,
    widgets::{
        DropdownHandle, PopupMenuEntry, PopupMenuHandle, PopupMenuInitialSelection,
        TooltipPopupRequest,
    },
};
use dpi::PhysicalPosition;

#[test]
fn widget_and_panel_publishers_share_order_and_consumer_lifetime() {
    let queue = PopupCommandQueue::new();
    let panel = queue.producer();
    let widget = panel.as_ref().clone();
    let first = PopupSourceId::new();
    let second = PopupSourceId::new();

    widget.request_popup_close(&first).unwrap();
    panel
        .publish(PopupCommand::Close {
            source_id: second.clone(),
        })
        .unwrap();
    drop(panel);
    assert!(matches!(queue.drain().as_slice(),
        [PopupCommand::Close {source_id: a}, PopupCommand::Close {source_id: b}]
            if a.matches(&first) && b.matches(&second)));

    drop(queue);
    assert_eq!(widget.request_popup_close(&first), Err(PopupQueueClosed));
}

#[test]
fn timing_publication_is_instance_owned_and_does_not_retain_pending_work() {
    use std::time::Duration;

    let queue = PopupCommandQueue::new();
    let independent = PopupCommandQueue::new();
    let producer = queue.producer();
    let cloned = producer.clone();
    independent.set_tooltip_delay(Duration::from_millis(900));
    queue.set_tooltip_delay(Duration::from_millis(250));
    assert_eq!(producer.tooltip_delay(), Duration::from_millis(250));
    assert_eq!(cloned.tooltip_delay(), Duration::from_millis(250));
    assert_eq!(queue.producer().tooltip_delay(), Duration::from_millis(250));

    assert_eq!(
        independent.producer().tooltip_delay(),
        Duration::from_millis(900)
    );

    // Reading timing must not touch a potentially borrowed publication buffer.
    let borrowed = queue.pending.borrow_mut();
    assert_eq!(producer.tooltip_delay(), Duration::from_millis(250));
    drop(borrowed);
    drop(queue);
    assert_eq!(producer.tooltip_delay(), Duration::from_millis(250));

    assert_eq!(
        producer.request_popup_close(&PopupSourceId::new()),
        Err(PopupQueueClosed)
    );

    assert!(independent.drain().is_empty());
}

#[test]
fn suggestion_requests_keep_all_rows_and_prepare_for_the_same_owner() {
    let commands = PopupCommandQueue::new();
    let source = PopupSourceId::new();
    let owner = WindowId::from_raw(43);
    commands
        .producer()
        .request_suggestions_open(
            source.clone(),
            owner,
            SuggestionRequest {
                items: Vec::from_fn(40, |index| format!("category {index}")),
                selected: None,
                anchor: RectAnchor {
                    rect: Rect::from_xywh(4.0, 5.0, 180.0, 24.0),
                    screen_position: PhysicalPosition::new(40, 50),
                },
            },
        )
        .unwrap();
    let [PopupCommand::Open { popup }] = <[_; 1]>::try_from(commands.drain())
        .unwrap_or_else(|_| panic!("one suggestion request is queued"))
    else {
        panic!("the suggestion request opens a list")
    };
    let PopupOpen::Suggestions { request, .. } = &popup else {
        panic!("suggestions retain their typed request")
    };
    assert_eq!(request.items.len(), 40);
    let fonts = FontContext::new(FontMgr::new());
    let popup = popup.into_popup(
        &fonts,
        &LiveAppearance::new(Appearance::Dark).reader(),
        true,
    );
    assert!(popup.source_matches(&source));
    assert_eq!(popup.owner_window_id(), owner);
    assert!(!popup.wants_focus());
    assert!(popup.accepts_owner_input());
    assert!(popup.retains_owner_focus());
}

#[test]
fn typed_and_prepared_opens_preserve_fifo_identity_and_captured_data() {
    let queue = PopupCommandQueue::new();
    let producer = queue.producer();
    assert!(queue.drain().is_empty());
    // IDs and dimensions distinguish requests without creating native owners.
    let owner = WindowId::from_raw(41);
    let other_owner = WindowId::from_raw(42);
    let dropdown_source = PopupSourceId::new();
    let menu_source = PopupSourceId::new();
    let tooltip_source = PopupSourceId::new();
    let handle = DropdownHandle::new(["fixture.original"], Some(0));
    producer
        .request_dropdown_open(
            dropdown_source.clone(),
            owner,
            DropdownPopupRequest {
                hints: Default::default(),
                style: Appearance::Dark.dropdown_style(),
                items: handle.items(),
                selected: handle.selected_index(),
                anchor: RectAnchor {
                    rect: Rect::from_xywh(2.0, 3.0, 160.0, 24.0),
                    screen_position: PhysicalPosition::new(20, 30),
                },
            },
        )
        .expect("the fixture consumer is owned");
    producer
        .request_popup_close(&dropdown_source)
        .expect("the fixture consumer is owned");
    let menu = PopupMenuHandle::new([PopupMenuEntry::action(7, "fixture.menu")]);
    producer
        .request_menu_open(
            menu_source.clone(),
            other_owner,
            PopupMenuPopupRequest {
                entries: menu.entries(),
                anchor: PopupAnchor::Beside(Rect::from_xywh(4.0, 5.0, 180.0, 24.0)),
                screen_position: PhysicalPosition::new(40, 50),
                logical_width: 180.0,

                max_logical_height: None,
                initial_selection: PopupMenuInitialSelection::None,
            },
        )
        .expect("the fixture consumer is owned");
    producer
        .request_popup_open(PopupWindow::tooltip(
            tooltip_source.clone(),
            owner,
            TooltipPopupRequest::new(
                String::from("fixture.tooltip"),
                Appearance::Dark.tooltip_style(),
                Rect::from_xywh(6.0, 7.0, 40.0, 20.0),
                (80.0, 24.0),
                PhysicalPosition::new(60, 70),
                1.0,
            ),
        ))
        .expect("the fixture consumer is owned");

    // Models may change after publication; request content remains the snapshot
    // captured by the producer, independently of later owner configuration.
    handle.set_items(["fixture.replacement"]);
    menu.set_entries(Vec::new());
    let snapshot = queue.drain();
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
            assert_eq!(request.anchor.rect.tl(), Point::new(2.0, 3.0));
            assert_eq!(
                request.anchor.screen_position,
                PhysicalPosition::new(20, 30)
            );
            assert_eq!(request.anchor.rect.width(), 160.0);
        }
        _ => panic!("the first queued fixture is a dropdown open"),
    }

    assert!(matches!(
        &snapshot[1],
        PopupCommand::Close { source_id } if source_id.matches(&dropdown_source)
    ));

    match &snapshot[2] {
        PopupCommand::Open {
            popup:
                PopupOpen::Menu {
                    source_id,
                    owner_window_id,
                    request,
                    ..
                },
        } => {
            assert!(source_id.matches(&menu_source));
            assert_eq!(*owner_window_id, other_owner);
            assert!(request.is_submenu());
            assert!(matches!(
                &request.entries[..],
                [PopupMenuEntry::Action { id: 7, label, .. }] if label == "fixture.menu"
            ));
            assert_eq!(request.anchor.origin(), Point::new(4.0, 5.0));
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

    let fonts = FontContext::new(FontMgr::new());
    let appearance = LiveAppearance::new(Appearance::Dark).reader();
    let expected = [
        Some((&dropdown_source, owner)),
        None,
        Some((&menu_source, other_owner)),
        Some((&tooltip_source, owner)),
    ];

    for (command, expected) in snapshot.into_iter().zip(expected) {
        if let PopupCommand::Open { popup } = command {
            let popup = popup.into_popup(&fonts, &appearance, true);
            let (source, owner) =
                expected.expect("each fixture open has an expected source and owner");
            assert!(popup.source_matches(source));
            assert_eq!(popup.owner_window_id(), owner);
        } else {
            assert!(expected.is_none());
        }
    }

    assert!(queue.drain().is_empty());
}

#[test]
fn draining_detaches_the_snapshot_before_followup_publication() {
    let queue = PopupCommandQueue::new();
    let producer = queue.producer();
    assert!(queue.drain().is_empty());
    let first = PopupSourceId::new();
    let later = PopupSourceId::new();
    producer
        .request_popup_close(&first)
        .expect("the fixture consumer is owned");
    let snapshot = queue.drain();
    producer
        .request_popup_close(&later)
        .expect("the fixture consumer is owned");
    assert!(
        matches!(&snapshot[..], [PopupCommand::Close { source_id }] if source_id.matches(&first))
    );
    assert!(matches!(
        &queue.drain()[..],
        [PopupCommand::Close { source_id }] if source_id.matches(&later)
    ));
    assert!(queue.drain().is_empty());
}

#[test]
fn owned_queues_isolate_producers_and_drains_on_the_same_thread() {
    let first = PopupCommandQueue::new();
    let second = PopupCommandQueue::new();
    let first_source = PopupSourceId::new();
    let second_source = PopupSourceId::new();
    first
        .producer()
        .publish(PopupCommand::Close {
            source_id: first_source.clone(),
        })
        .expect("the first fixture queue is still owned");
    second
        .producer()
        .publish(PopupCommand::Close {
            source_id: second_source.clone(),
        })
        .expect("the second fixture queue is still owned");
    assert!(matches!(
        &first.drain()[..],
        [PopupCommand::Close { source_id }] if source_id.matches(&first_source)
    ));
    assert!(first.drain().is_empty());
    assert!(matches!(
        &second.drain()[..],
        [PopupCommand::Close { source_id }] if source_id.matches(&second_source)
    ));
    assert!(second.drain().is_empty());
}

#[test]
fn cloned_producers_publish_after_a_detached_snapshot_without_holding_its_borrow() {
    let queue = PopupCommandQueue::new();
    let producer = queue.producer();
    let clone = producer.clone();
    let first = PopupSourceId::new();
    let later = PopupSourceId::new();
    producer
        .publish(PopupCommand::Close {
            source_id: first.clone(),
        })
        .expect("the fixture queue is still owned");
    let snapshot = queue.drain();

    for command in &snapshot {
        assert!(matches!(command, PopupCommand::Close { source_id } if source_id.matches(&first)));
        // Model a consumer callback while it processes the detached snapshot.
        // Reentry here would panic if drain retained the queue's RefCell borrow.
        clone
            .publish(PopupCommand::Close {
                source_id: later.clone(),
            })
            .expect("the fixture queue remains owned during snapshot processing");
    }

    assert_eq!(snapshot.len(), 1);
    assert!(matches!(
        &queue.drain()[..],
        [PopupCommand::Close { source_id }] if source_id.matches(&later)
    ));
    assert!(queue.drain().is_empty());
}

#[test]
fn consumer_drop_releases_pending_storage_and_closes_every_producer() {
    let queue = PopupCommandQueue::new();
    let storage = Rc::downgrade(&queue.pending);
    let producer = queue.producer();
    let clone = producer.clone();
    producer
        .publish(PopupCommand::Close {
            source_id: PopupSourceId::new(),
        })
        .expect("the fixture queue owns the pending payload");
    drop(queue);

    assert!(
        storage.upgrade().is_none(),
        "producers cannot retain pending storage after consumer drop"
    );

    for producer in [producer, clone] {
        assert_eq!(
            producer.publish(PopupCommand::Close {
                source_id: PopupSourceId::new()
            }),
            Err(PopupQueueClosed)
        );
    }

    assert!(storage.upgrade().is_none());
}

#[test]
fn detached_prepared_payload_survives_consumer_drop_without_reviving_the_queue() {
    let queue = PopupCommandQueue::new();
    let producer = queue.producer();
    let source = PopupSourceId::new();
    let owner = WindowId::from_raw(43);
    // Tooltip preparation needs no native window, GPU or input/clipboard service.
    producer
        .publish(PopupCommand::Open {
            popup: PopupOpen::Prepared(Box::new(PopupWindow::tooltip(
                source.clone(),
                owner,
                TooltipPopupRequest::new(
                    String::from("fixture.detached"),
                    Appearance::Dark.tooltip_style(),
                    Rect::from_xywh(6.0, 7.0, 40.0, 20.0),
                    (80.0, 24.0),
                    PhysicalPosition::new(60, 70),
                    1.0,
                ),
            ))),
        })
        .expect("the fixture queue retains the prepared payload");
    let snapshot = queue.drain();
    drop(queue);
    let [PopupCommand::Open { popup }] = <[_; 1]>::try_from(snapshot)
        .unwrap_or_else(|_| panic!("the detached fixture contains exactly one open"))
    else {
        panic!("the detached fixture is a prepared open");
    };

    let fonts = FontContext::new(FontMgr::new());
    let appearance = LiveAppearance::new(Appearance::Dark).reader();
    let popup = popup.into_popup(&fonts, &appearance, true);
    assert!(popup.source_matches(&source));
    assert_eq!(popup.owner_window_id(), owner);

    assert_eq!(
        producer.publish(PopupCommand::Close { source_id: source }),
        Err(PopupQueueClosed)
    );
}

#[test]
fn typed_menu_payloads_retain_weak_originating_producers_without_owning_the_consumer() {
    let queue = PopupCommandQueue::new();
    let storage = Rc::downgrade(&queue.pending);
    let producer = queue.producer();
    let source = PopupSourceId::new();
    let owner = WindowId::from_raw(48);

    let request = || PopupMenuPopupRequest {
        entries: Vec::new(),
        anchor: PopupAnchor::Point(Point::new(4.0, 5.0)),
        screen_position: PhysicalPosition::new(40, 50),
        logical_width: 180.0,

        max_logical_height: None,
        initial_selection: PopupMenuInitialSelection::None,
    };

    producer
        .request_menu_open(source.clone(), owner, request())
        .expect("the detached fixture's consumer is owned");
    let snapshot = queue.drain();
    // Leave another menu in storage: its captured producer must not form a
    // reference cycle that keeps either the consumer or pending payload alive.
    producer
        .request_menu_open(PopupSourceId::new(), owner, request())
        .expect("the pending fixture's consumer is owned");
    drop(queue);
    assert!(storage.upgrade().is_none());
    let [
        PopupCommand::Open {
            popup:
                PopupOpen::Menu {
                    source_id,
                    owner_window_id,
                    request,
                    producer: captured,
                },
        },
    ] = <[_; 1]>::try_from(snapshot)
        .unwrap_or_else(|_| panic!("the detached fixture contains one menu"))
    else {
        panic!("the detached payload is a typed menu");
    };

    assert!(source_id.matches(&source));
    assert_eq!(owner_window_id, owner);
    assert_eq!(request.logical_width, 180.0);
    assert!(Weak::ptr_eq(&producer.pending, &captured.pending));
    assert_eq!(captured.request_popup_close(&source), Err(PopupQueueClosed));
    assert!(storage.upgrade().is_none());
}
