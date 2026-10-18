//! Explicit menu tooltip font inputs and logical/desktop placement contracts.
//!
//! These tests shape embedded text but create no native popup or owner. Font
//! absence is explicit and cannot be filled by another runtime's manager.

use super::*;
use crate::FontContext;
use crate::widgets::PopupMenuHandle;

fn menu(fonts: Option<FontContext>) -> MenuPopup {
    let entries = vec![PopupMenuEntry::action(7, "fixture.action")];
    MenuPopup::new(
        PopupMenuPopupRequest {
            handle: PopupMenuHandle::new(entries.clone()),
            entries,
            logical_position: Point::new(5.0, 6.0),
            screen_position: PhysicalPosition::new(-200, 350),
            logical_width: 200.0,
            native_owner: None,
            is_submenu: false,
        },
        fonts,
    )
}

#[test]
fn omitted_fonts_keep_tooltip_measurement_unavailable() {
    let _other_menu = menu(Some(FontContext::new(skia_safe::FontMgr::new())));
    let without_fonts = menu(None);
    assert!(
        without_fonts
            .tooltip_request(MenuTooltipTarget::Entry(0), "fixture.tooltip")
            .is_none()
    );
}

#[test]
fn supplied_fonts_measure_tooltips_and_preserve_placement_and_source_identity() {
    let menu = menu(Some(FontContext::new(skia_safe::FontMgr::new())));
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
        assert!(request.logical_position.x >= 0.0);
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
