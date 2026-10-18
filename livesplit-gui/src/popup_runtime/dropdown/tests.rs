//! Font-dependent row geometry, selection scrolling and hit testing without windows.
//!
//! Fixtures supply fonts explicitly or select the fixed-row fallback; no native
//! window, clipboard or runtime lookup participates in measurement or CPU painting.

use super::*;
use crate::widgets::{DropdownHandle, DropdownStyle};
use winit::dpi::PhysicalPosition;

// More than one viewport of rows exercises initial selection visibility. A narrow
// popup and repeated words force wrapping with the embedded text font.
const ITEM_COUNT: usize = 12;
const ROW_HEIGHT: f32 = 20.0;
const WIDTH: f32 = 120.0;

fn request(text: &str) -> DropdownPopupRequest {
    let items = vec![String::from(text); ITEM_COUNT];
    DropdownPopupRequest {
        handle: DropdownHandle::new(items.clone(), Some(ITEM_COUNT - 1)),
        style: DropdownStyle {
            popup_item_height: ROW_HEIGHT,
            ..DropdownStyle::default()
        },
        items,
        selected: Some(ITEM_COUNT - 1),
        logical_position: Point::new(0.0, 0.0),
        screen_position: PhysicalPosition::new(0, 0),
        logical_width: WIDTH as f64,
        native_owner: None,
    }
}

#[test]
fn omitted_fonts_preserve_fixed_rows_and_initial_selection_visibility() {
    let mut popup = DropdownPopup::new(request("fixture.row"), None);
    let metrics = popup.metrics();
    let viewport = ROW_HEIGHT * DropdownPopup::MAX_VISIBLE_ITEMS as f32;
    assert_eq!(metrics.item_heights, vec![ROW_HEIGHT; ITEM_COUNT]);
    assert_eq!(popup.popup_height(), viewport as f64);
    assert_eq!(
        popup.scroll_offset,
        ROW_HEIGHT * ITEM_COUNT as f32 - viewport
    );
    assert_eq!(
        popup.hit_test(WIDTH, Point::new(1.0, viewport - 1.0)),
        Some(ITEM_COUNT - 1)
    );
    assert!(popup.move_active(-1));
    assert!(popup.commit_active_selection());
    assert_eq!(popup.request.handle.selected_index(), Some(ITEM_COUNT - 2));
}

#[test]
fn supplied_fonts_align_wrapped_rows_initial_scroll_hit_testing_and_paint() -> GuiResult<()> {
    let fonts = FontContext::new(skia_safe::FontMgr::new());
    let mut popup = DropdownPopup::new(
        request("wrapped row words wrapped row words wrapped row words"),
        Some(fonts.clone()),
    );
    let metrics = popup.metrics();
    assert!(
        metrics
            .item_heights
            .iter()
            .all(|&height| height > ROW_HEIGHT)
    );
    assert_eq!(
        metrics.viewport_height,
        ROW_HEIGHT * DropdownPopup::MAX_VISIBLE_ITEMS as f32
    );
    assert_eq!(
        popup.scroll_offset,
        metrics.total_height - metrics.viewport_height
    );
    let width = popup.content_width(WIDTH);
    assert!(width < WIDTH);
    let last_row = popup.item_rect_with_metrics(ITEM_COUNT - 1, width, &metrics);
    assert!(last_row.top >= 0.0 && last_row.bottom <= metrics.viewport_height);
    assert_eq!(
        popup.hit_test(WIDTH, Point::new(1.0, last_row.center_y())),
        Some(ITEM_COUNT - 1)
    );
    assert_eq!(
        popup.hit_test(WIDTH, Point::new(1.0, metrics.viewport_height + 1.0)),
        None
    );
    let mut surface =
        skia_safe::surfaces::raster_n32_premul((WIDTH as i32, metrics.viewport_height as i32))
            .ok_or_else(|| std::io::Error::other("dropdown fixture surface allocation failed"))?;
    popup.render(surface.canvas(), &fonts, WIDTH, metrics.viewport_height)?;
    assert_eq!(
        popup.scroll_offset,
        metrics.total_height - metrics.viewport_height
    );
    Ok(())
}
