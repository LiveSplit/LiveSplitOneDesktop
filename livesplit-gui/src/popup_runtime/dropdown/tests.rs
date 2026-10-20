//! Font-dependent row geometry, selection scrolling and hit testing without windows.
//!
//! Fixtures supply fonts explicitly or select the fixed-row fallback; no native
//! window, clipboard or runtime lookup participates in measurement or CPU painting.

use super::*;
use crate::theme::{Appearance, LiveAppearance};
use crate::widgets::{DropdownHandle, DropdownStyle};
use skia_safe::{AlphaType, ColorType, ImageInfo};
use winit::dpi::PhysicalPosition;

// More than one viewport of rows exercises initial selection visibility. A narrow
// popup and repeated words force wrapping with the embedded text font.
const ITEM_COUNT: usize = 12;
const ROW_HEIGHT: f32 = 20.0;
const WIDTH: f32 = 120.0;

#[test]
fn row_navigation_wraps_scrolls_and_commits_without_changing_the_model_early() {
    let mut popup = DropdownPopup::new(
        request("fixture.row"),
        None,
        LiveAppearance::new(Appearance::Dark).reader(),
    );
    let original = popup.request.handle.selected_index();
    for (initial, direction, expected) in [
        (Some(ITEM_COUNT - 1), RowDirection::Next, 0),
        (Some(0), RowDirection::Previous, ITEM_COUNT - 1),
        (None, RowDirection::Next, 1),
        (None, RowDirection::Previous, ITEM_COUNT - 1),
    ] {
        popup.active_index = initial;
        popup.hovered_index = Some(3);
        assert!(popup.move_active(direction));
        assert_eq!(popup.active_index, Some(expected));
        assert!(popup.hovered_index.is_none());
        let metrics = popup.metrics();
        let rect = popup.item_rect_with_metrics(expected, popup.content_width(WIDTH), &metrics);
        assert!(rect.top >= 0.0 && rect.bottom <= metrics.viewport_height);
        assert_eq!(popup.request.handle.selected_index(), original);
    }
    popup.active_index = Some(0);
    assert!(popup.commit_active_selection());
    assert_eq!(popup.request.handle.selected_index(), Some(0));
    popup.request.items.clear();
    popup.active_index = None;
    popup.hovered_index = Some(3);
    assert!(!popup.move_active(RowDirection::Next));
    assert_eq!(popup.active_index, None);
    assert_eq!(popup.hovered_index, Some(3));
}

fn request(text: &str) -> DropdownPopupRequest {
    let items = vec![String::from(text); ITEM_COUNT];
    DropdownPopupRequest {
        handle: DropdownHandle::new(items.clone(), Some(ITEM_COUNT - 1)),
        style: DropdownStyle {
            popup_item_height: ROW_HEIGHT,
            ..Appearance::Dark.dropdown_style()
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
    let mut popup = DropdownPopup::new(
        request("fixture.row"),
        None,
        LiveAppearance::new(Appearance::Dark).reader(),
    );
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
    assert!(popup.move_active(RowDirection::Previous));
    assert!(popup.commit_active_selection());
    assert_eq!(popup.request.handle.selected_index(), Some(ITEM_COUNT - 2));
}

#[test]
fn supplied_fonts_align_wrapped_rows_initial_scroll_hit_testing_and_paint() -> GuiResult<()> {
    let fonts = FontContext::new(skia_safe::FontMgr::new());
    let mut popup = DropdownPopup::new(
        request("wrapped row words wrapped row words wrapped row words"),
        Some(fonts.clone()),
        LiveAppearance::new(Appearance::Dark).reader(),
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

fn pixels(popup: &mut DropdownPopup, fonts: &FontContext) -> GuiResult<Vec<u8>> {
    let height = popup.popup_height() as i32;
    let mut surface = skia_safe::surfaces::raster_n32_premul((WIDTH as i32, height))
        .ok_or_else(|| std::io::Error::other("dropdown paint fixture allocation failed"))?;
    popup.render(surface.canvas(), fonts, WIDTH, height as f32)?;
    let info = ImageInfo::new(
        (WIDTH as i32, height),
        ColorType::RGBA8888,
        AlphaType::Premul,
        None,
    );
    let row_bytes = WIDTH as usize * 4;
    let mut pixels = vec![0; row_bytes * height as usize];
    if !surface
        .canvas()
        .read_pixels(&info, &mut pixels, row_bytes, (0, 0))
    {
        return Err(std::io::Error::other("dropdown paint fixture readback failed").into());
    }
    Ok(pixels)
}

#[test]
fn live_scrollbar_appearance_preserves_captured_rows_selection_and_dragging() -> GuiResult<()> {
    let fonts = FontContext::new(skia_safe::FontMgr::new());
    let mut owner = LiveAppearance::new(Appearance::Dark);
    let reader = owner.reader();
    let mut popup = DropdownPopup::new(request("fixture.row"), Some(fonts.clone()), reader.clone());
    let handle = popup.request.handle.clone();
    let captured_colors = popup.request.style.colors;
    let before = pixels(&mut popup, &fonts)?;
    let scroll_offset = popup.scroll_offset;
    let layout = popup
        .scrollbar_layout(WIDTH)
        .expect("the twelve-row fixture overflows its ten-row viewport");
    let geometry = (layout.track_rect, layout.thumb_rect);

    owner.set(Appearance::Light);
    let preview = pixels(&mut popup, &fonts)?;
    assert_ne!(before, preview);
    let current = popup
        .scrollbar_layout(WIDTH)
        .expect("appearance preserves the fixture's overflowing rows");
    assert_eq!((current.track_rect, current.thumb_rect), geometry);
    assert_eq!(popup.scroll_offset, scroll_offset);
    assert_eq!(popup.request.style.colors.fill, captured_colors.fill);
    assert_eq!(
        popup.request.style.colors.popup_selected_fill,
        captured_colors.popup_selected_fill
    );
    assert_eq!(handle.selected_index(), Some(ITEM_COUNT - 1));
    let mut opened = DropdownPopup::new(request("fixture.row"), Some(fonts.clone()), reader);
    assert_eq!(preview, pixels(&mut opened, &fonts)?);
    let mut independent = DropdownPopup::new(
        request("fixture.row"),
        Some(fonts.clone()),
        LiveAppearance::new(Appearance::Dark).reader(),
    );
    assert_eq!(before, pixels(&mut independent, &fonts)?);
    owner.set(Appearance::Dark);
    assert_eq!(before, pixels(&mut popup, &fonts)?);

    // A preference preview must not end an in-progress scrollbar drag or turn it
    // into a row selection. Drive the normal pointer path across that change.
    let thumb_center = Point::new(layout.thumb_rect.center_x(), layout.thumb_rect.center_y());
    popup.handle_cursor_moved(thumb_center);
    popup.handle_mouse_input(ElementState::Pressed, MouseButton::Left);
    let drag_offset = popup.scrollbar_drag_thumb_offset_y;
    assert!(drag_offset.is_some());
    owner.set(Appearance::Light);
    pixels(&mut popup, &fonts)?;
    assert_eq!(popup.scrollbar_drag_thumb_offset_y, drag_offset);
    popup.handle_cursor_moved(Point::new(thumb_center.x, layout.track_rect.top));
    assert_eq!(popup.scroll_offset, 0.0);
    popup.handle_mouse_input(ElementState::Released, MouseButton::Left);
    assert!(popup.scrollbar_drag_thumb_offset_y.is_none());
    assert_eq!(handle.selected_index(), Some(ITEM_COUNT - 1));
    Ok(())
}
