//! Explicit menu tooltip font inputs and logical/desktop placement contracts.
//!
//! These tests shape embedded text but create no native popup or owner. Font
//! absence is explicit and cannot be filled by another runtime's manager.

use super::*;
use crate::FontContext;
use crate::theme::{Appearance, AppearanceHandle, LiveAppearance};
use crate::widgets::PopupMenuHandle;

fn menu(fonts: Option<FontContext>, appearance: AppearanceHandle) -> MenuPopup {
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
        appearance,
    )
}

#[test]
fn omitted_fonts_keep_tooltip_measurement_unavailable() {
    let _other_menu = menu(
        Some(FontContext::new(skia_safe::FontMgr::new())),
        LiveAppearance::new(Appearance::Dark).reader(),
    );
    let without_fonts = menu(None, LiveAppearance::new(Appearance::Dark).reader());
    assert!(
        without_fonts
            .tooltip_request(MenuTooltipTarget::Entry(0), "fixture.tooltip")
            .is_none()
    );
}

#[test]
fn supplied_fonts_measure_tooltips_and_preserve_placement_and_source_identity() {
    let menu = menu(
        Some(FontContext::new(skia_safe::FontMgr::new())),
        LiveAppearance::new(Appearance::Dark).reader(),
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

#[test]
fn tooltip_requests_snapshot_the_originating_appearance_at_construction() {
    let fonts = FontContext::new(skia_safe::FontMgr::new());
    let mut owner = LiveAppearance::new(Appearance::Dark);
    let popup = menu(Some(fonts.clone()), owner.reader());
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
    let independent = menu(Some(fonts), LiveAppearance::new(Appearance::Dark).reader());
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
