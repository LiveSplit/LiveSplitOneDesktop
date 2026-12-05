//! Font-dependent row geometry, selection scrolling and hit testing without windows.
//!
//! Fixtures supply fonts explicitly or select the fixed-row fallback; no native
//! window, clipboard or runtime lookup participates in measurement or CPU painting.

use crate::{
    ClickSettings, Window,
    appearance::theme::{Appearance, LiveAppearance},
    graphics::{AlphaType, ColorType, ImageInfo, surfaces, text::FontMgr},
    host::window::anchor::RectAnchor,
    interaction::events::{ElementState, Key, KeyEvent, KeyLocation, NamedKey, PhysicalKey},
    platform::window::popup::POPUP_CHROME,
    popup::content::{Input, PopupContent, dropdown::*},
    widgets::{DropdownStyle, Event},
};
use dpi::PhysicalPosition;
use std::{assert_matches, io};

fn key(logical_key: Key) -> KeyEvent {
    KeyEvent {
        physical_key: PhysicalKey::Unidentified,
        key_without_modifiers: logical_key.clone(),
        logical_key,
        text: None,
        location: KeyLocation::Standard,
        state: ElementState::Pressed,
        repeat: false,
        text_with_all_modifiers: None,
    }
}

#[test]
fn pointer_opened_suggestions_start_at_the_nearest_boundary_on_first_navigation() {
    for (direction, expected) in [
        (NamedKey::ArrowDown, 0),
        (NamedKey::ArrowUp, ITEM_COUNT - 1),
    ] {
        let mut request = request("fixture.row");
        request.selected = None;

        let mut popup = DropdownPopup::suggestions(
            request,
            None,
            LiveAppearance::new(Appearance::Dark).reader(),
        );

        assert!(popup.active_index.is_none());

        let update = popup.handle_keyboard_input(&key(Key::Named(direction)));
        assert_eq!(popup.active_index, Some(expected));
        assert!(update.result.is_none() && !update.should_close());
    }
}

#[test]
fn interpreted_list_navigation_stays_in_the_popup_while_editing_and_tab_return() {
    use crate::text::editor::Movement;

    let mut popup = DropdownPopup::suggestions(
        request("fixture.row"),
        None,
        LiveAppearance::new(Appearance::Dark).reader(),
    );

    let up = EditCommand::Move {
        movement: Movement::Up,
        extend: false,
    };

    assert!(popup.return_edit_to_owner(up, false).is_none());

    assert!(!popup.handle_edit_command(up, false).should_close());

    assert_eq!(popup.active_index, Some(ITEM_COUNT - 2));

    assert!(
        popup
            .return_edit_to_owner(EditCommand::Copy, false)
            .unwrap()
            .result
            .is_none()
    );

    assert_eq!(
        popup
            .return_edit_to_owner(EditCommand::NextField { backwards: false }, false)
            .unwrap()
            .result,
        Some(PopupValue::Suggestion(ITEM_COUNT - 2))
    );

    assert!(
        !popup
            .handle_edit_command(EditCommand::InsertNewline, true)
            .should_close()
    );

    assert_eq!(
        popup
            .handle_edit_command(EditCommand::InsertNewline, false)
            .result,
        Some(PopupValue::Suggestion(ITEM_COUNT - 2))
    );
}

#[test]
fn suggestion_keyboard_browsing_commits_only_on_enter_and_escape_preserves_the_value() {
    for accept in [false, true] {
        let mut request = request("fixture.row");
        request.selected = Some(0);

        let mut popup = DropdownPopup::suggestions(
            request,
            None,
            LiveAppearance::new(Appearance::Dark).reader(),
        );

        let down = popup.handle_keyboard_input(&key(Key::Named(NamedKey::ArrowDown)));

        assert_eq!(popup.active_index, Some(1));
        assert_eq!(popup.request.selected, Some(0));
        assert!(down.result.is_none() && !down.should_close());

        let event = key(Key::Named(if accept {
            NamedKey::Enter
        } else {
            NamedKey::Escape
        }));
        let update = popup.handle_keyboard_input(&event);
        assert!(update.should_close());
        assert_eq!(update.result, accept.then_some(PopupValue::Suggestion(1)));
    }
}

#[test]
fn editable_suggestions_return_typing_and_tab_to_their_owner_but_select_only_lists_do_not() {
    let popup = DropdownPopup::suggestions(
        request("fixture.row"),
        None,
        LiveAppearance::new(Appearance::Dark).reader(),
    );

    for logical_key in [
        Key::Character(" ".into()),
        Key::Character("é".into()),
        Key::Named(NamedKey::Backspace),
        Key::Named(NamedKey::ArrowLeft),
    ] {
        let handoff = popup.return_key_to_owner(&key(logical_key)).unwrap();
        assert!(handoff.result.is_none());
    }

    let handoff = popup
        .return_key_to_owner(&key(Key::Named(NamedKey::Tab)))
        .unwrap();
    assert_eq!(handoff.result, Some(PopupValue::Suggestion(ITEM_COUNT - 1)));

    let mut selection = DropdownPopup::new(
        request("fixture.row"),
        None,
        LiveAppearance::new(Appearance::Dark).reader(),
    );

    let space = key(Key::Character(" ".into()));
    assert!(selection.return_key_to_owner(&space).is_none());

    assert_eq!(
        selection.handle_keyboard_input(&space).result,
        Some(PopupValue::Dropdown(ITEM_COUNT - 1))
    );
}

// More than one viewport of rows exercises initial selection visibility. A narrow
// popup and repeated words force wrapping with the embedded text font.
const ITEM_COUNT: usize = 12;
const ROW_HEIGHT: f32 = 20.0;
const WIDTH: f32 = 120.0;

#[test]
fn muted_options_keep_their_selection_actions_and_use_the_advisory_color() -> GuiResult<()> {
    use crate::widgets::DropdownHandle;

    let fonts = FontContext::new(FontMgr::new());
    let mut input = request("fixture.row");
    input.selected = Some(0);
    let model = DropdownHandle::new(input.items.clone(), input.selected);
    model.set_muted_options("fixture.hint", |index| index == 1);
    let mut popup = DropdownPopup::new(
        input,
        Some(fonts.clone()),
        LiveAppearance::new(Appearance::Dark).reader(),
    );
    let normal = pixels(&mut popup, &fonts)?;
    popup.request.hints = model.item_hints();
    assert!(pixels(&mut popup, &fonts)? != normal);
    let mut builder = AccessibilityBuilder::new("", Rect::from_wh(WIDTH, 200.0));
    let nodes = popup.accessibility_nodes(&mut builder);
    let (tree, _) = builder.finish(nodes).into_parts();
    let option = &tree
        .nodes
        .iter()
        .find(|(_, node)| node.description() == Some("fixture.hint"))
        .unwrap()
        .1;
    assert!(!option.is_disabled());
    assert!(option.supports_action(crate::accesskit::Action::Click));
    popup.handle_keyboard_input(&key(Key::Named(NamedKey::ArrowDown)));
    assert_eq!(
        popup
            .handle_keyboard_input(&key(Key::Named(NamedKey::Enter)))
            .result,
        Some(PopupValue::Dropdown(1))
    );
    Ok(())
}

#[test]
fn changing_the_highlight_recolors_only_affected_visible_paragraphs() -> GuiResult<()> {
    let fonts = FontContext::new(FontMgr::new());
    let mut input = request("fixture.row");
    input.style.colors.popup_selected_text = Color::YELLOW;

    let mut popup = DropdownPopup::new(
        input,
        Some(fonts.clone()),
        LiveAppearance::new(Appearance::Dark).reader(),
    );

    let before = pixels(&mut popup, &fonts)?;
    let measured = popup.measured_rows.get();
    let painted = popup.painted_rows.get();
    pixels(&mut popup, &fonts)?;
    assert_eq!(popup.painted_rows.get(), painted);
    popup.active_index = Some(ITEM_COUNT - 2);
    assert_ne!(pixels(&mut popup, &fonts)?, before);
    assert_eq!(popup.painted_rows.get(), painted + 2);
    assert_eq!(popup.measured_rows.get(), measured);
    pixels(&mut popup, &fonts)?;
    assert_eq!(popup.painted_rows.get(), painted + 2);
    Ok(())
}

#[test]
#[ignore = "manual CPU-only font-list profiling; no native windows"]
fn font_list_hot_path_profile() -> GuiResult<()> {
    use std::time::Instant;

    // Logical pixels: a repeatable narrow viewport that wraps longer family names.
    const PROFILE_WIDTH: f32 = 220.0;
    // A small input burst exposes repeated work without a machine-specific limit.
    const POINTER_EVENTS: usize = 16;
    let fonts = FontContext::new(FontMgr::new());
    let families: Vec<_> = fonts.manager().family_names().collect();
    assert!(!families.is_empty());
    eprintln!("installed families={}", families.len());

    for count in [64, 256, 1024] {
        let mut input = request("");
        input.items = families.iter().cycle().take(count).cloned().collect();
        input.style = Appearance::Dark.dropdown_style();
        input.anchor.rect.right = input.anchor.rect.left + PROFILE_WIDTH;
        input.selected = Some(count - 1);
        let start = Instant::now();

        let mut popup = DropdownPopup::new(
            input,
            Some(fonts.clone()),
            LiveAppearance::new(Appearance::Dark).reader(),
        );

        let open = start.elapsed();
        let before = popup.measured_rows.get();
        let start = Instant::now();

        for index in 0..POINTER_EVENTS {
            popup.handle_cursor_moved(Point::new(20.0, 20.0 + index as f32));
        }

        let hover = start.elapsed();
        let measured = popup.measured_rows.get() - before;
        let height = popup.popup_height() as i32;
        let mut surface = surfaces::raster_n32_premul((PROFILE_WIDTH as i32, height)).unwrap();
        let before = popup.measured_rows.get();
        let start = Instant::now();
        popup.render(
            surface.canvas(),
            &fonts,
            PROFILE_WIDTH,
            height as f32,
            false,
            POPUP_CHROME,
        )?;
        let paint = start.elapsed();
        let paint_measured = popup.measured_rows.get() - before;
        let before = popup.measured_rows.get();
        let start = Instant::now();
        popup.render(
            surface.canvas(),
            &fonts,
            PROFILE_WIDTH,
            height as f32,
            false,
            POPUP_CHROME,
        )?;

        eprintln!(
            "rows={count} open={open:?} hover={hover:?} hover_measured_rows={measured} paint={paint:?} paint_measured_rows={paint_measured} warm_paint={:?} warm_measured_rows={} retained_paragraphs={}",
            start.elapsed(),
            popup.measured_rows.get() - before,
            popup.cache.visible_paragraphs.retained_rows()
        );
    }

    Ok(())
}

#[test]
fn row_navigation_wraps_scrolls_and_commits_without_changing_the_model_early() {
    let mut popup = DropdownPopup::new(
        request("fixture.row"),
        None,
        LiveAppearance::new(Appearance::Dark).reader(),
    );

    let original = popup.request.selected;

    for (initial, direction, expected) in [
        (Some(ITEM_COUNT - 1), RowDirection::Next, 0),
        (Some(0), RowDirection::Previous, ITEM_COUNT - 1),
        (None, RowDirection::Next, 0),
        (None, RowDirection::Previous, ITEM_COUNT - 1),
    ] {
        popup.active_index = initial;
        popup.hovered_index = Some(3);
        assert!(popup.move_active(direction));
        assert_eq!(popup.active_index, Some(expected));
        assert!(popup.hovered_index.is_none());
        let metrics = popup.metrics();
        let rect = popup.item_rect_with_metrics(expected, WIDTH, &metrics);
        assert!(rect.top >= 0.0 && rect.bottom <= metrics.viewport_height);
        assert_eq!(popup.request.selected, original);
    }

    popup.active_index = Some(0);
    assert_eq!(popup.commit_active_selection(), Some(0));
    assert_eq!(popup.request.selected, original);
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
        hints: Default::default(),
        style: DropdownStyle {
            popup_item_height: ROW_HEIGHT,
            ..Appearance::Dark.dropdown_style()
        },
        items,
        selected: Some(ITEM_COUNT - 1),
        anchor: RectAnchor {
            rect: Rect::from_xywh(0.0, 0.0, WIDTH, 24.0),
            screen_position: PhysicalPosition::new(0, 0),
        },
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

    drop(metrics);
    assert!(popup.move_active(RowDirection::Previous));
    assert_eq!(popup.commit_active_selection(), Some(ITEM_COUNT - 2));
}

#[test]
fn supplied_fonts_align_wrapped_rows_initial_scroll_hit_testing_and_paint() -> GuiResult<()> {
    let fonts = FontContext::new(FontMgr::new());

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

    let last_row = popup.item_rect_with_metrics(ITEM_COUNT - 1, WIDTH, &metrics);
    let label = popup.row_layout(WIDTH);
    let track = popup.scrollbar_layout(WIDTH).unwrap().track_rect;
    assert_eq!(last_row.width(), WIDTH);
    assert!(label.label_left + label.label_width <= track.left);
    assert_eq!(popup.hit_test(WIDTH, track.center()), None);
    assert!(last_row.top >= 0.0 && last_row.bottom <= metrics.viewport_height);

    assert_eq!(
        popup.hit_test(WIDTH, Point::new(1.0, last_row.center_y())),
        Some(ITEM_COUNT - 1)
    );

    assert_eq!(
        popup.hit_test(WIDTH, Point::new(1.0, metrics.viewport_height + 1.0)),
        None
    );

    let height = metrics.viewport_height;
    let max_scroll = metrics.total_height - height;
    drop(metrics);
    let mut surface = surfaces::raster_n32_premul((WIDTH as i32, height as i32))
        .ok_or_else(|| io::Error::other("dropdown fixture surface allocation failed"))?;
    popup.render(surface.canvas(), &fonts, WIDTH, height, false, POPUP_CHROME)?;
    assert_eq!(popup.scroll_offset, max_scroll);
    Ok(())
}

#[track_caller]
fn pixels(popup: &mut DropdownPopup, fonts: &FontContext) -> GuiResult<Vec<u8>> {
    let height = popup.popup_height() as i32;
    let mut surface = surfaces::raster_n32_premul((WIDTH as i32, height))
        .ok_or_else(|| io::Error::other("dropdown paint fixture allocation failed"))?;
    popup.render(
        surface.canvas(),
        fonts,
        WIDTH,
        height as f32,
        false,
        POPUP_CHROME,
    )?;

    let info = ImageInfo::new(
        (WIDTH as i32, height),
        ColorType::RGBA8888,
        AlphaType::Premul,
    );

    let row_bytes = WIDTH as usize * 4;
    let mut pixels = vec![0; row_bytes * height as usize];

    if !surface
        .canvas()
        .read_pixels(&info, &mut pixels, row_bytes, (0, 0))
    {
        return Err(io::Error::other("dropdown paint fixture readback failed").into());
    }

    Ok(pixels)
}

#[test]
fn live_scrollbar_appearance_preserves_captured_rows_selection_and_dragging() -> GuiResult<()> {
    let fonts = FontContext::new(FontMgr::new());
    let mut owner = LiveAppearance::new(Appearance::Dark);
    let reader = owner.reader();
    let mut popup = DropdownPopup::new(request("fixture.row"), Some(fonts.clone()), reader.clone());
    let captured_colors = popup.request.style.colors;
    let before = pixels(&mut popup, &fonts)?;
    let scroll_offset = popup.scroll_offset;
    let layout = popup
        .scrollbar_layout(WIDTH)
        .expect("the twelve-row fixture overflows its ten-row viewport");
    let geometry = (layout.track_rect, layout.painted_thumb());

    owner.set(Appearance::Light);
    let preview = pixels(&mut popup, &fonts)?;
    assert_ne!(before, preview);
    let current = popup
        .scrollbar_layout(WIDTH)
        .expect("appearance preserves the fixture's overflowing rows");
    assert_eq!((current.track_rect, current.painted_thumb()), geometry);
    assert_eq!(popup.scroll_offset, scroll_offset);
    assert_eq!(popup.request.style.colors.fill, captured_colors.fill);

    assert_eq!(
        popup.request.style.colors.popup_selected_fill,
        captured_colors.popup_selected_fill
    );

    assert_eq!(popup.request.selected, Some(ITEM_COUNT - 1));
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
    let thumb_center = layout.painted_thumb().center();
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
    assert_eq!(popup.request.selected, Some(ITEM_COUNT - 1));
    Ok(())
}

fn catalog_request() -> DropdownPopupRequest {
    // A large authored catalog, independent of installed fonts, reproduces the
    // all-row shaping cost. Labels wrap at the existing narrow fixture width.
    const CATALOG_ROWS: usize = 512;
    let mut input = request("");
    input.items = (0..CATALOG_ROWS)
        .map(|index| format!("module family {index} with wrapped words"))
        .collect();
    input.selected = Some(CATALOG_ROWS - 1);
    input
}

#[test]
fn unchanged_input_and_paint_do_not_reshape_the_catalog_or_visible_labels() -> GuiResult<()> {
    let fonts = FontContext::new(FontMgr::new());
    let mut owner = LiveAppearance::new(Appearance::Dark);
    let mut popup = DropdownPopup::new(catalog_request(), Some(fonts.clone()), owner.reader());
    // Establish the pointer highlight before counting steady-state paints.
    // It uses different text from the opening keyboard selection.
    popup.handle_cursor_moved(Point::new(12.0, 0.0));
    pixels(&mut popup, &fonts)?;
    let measured = popup.measured_rows.get();
    let painted = popup.painted_rows.get();
    assert!(measured > 0 && painted > 0);

    for appearance in [Appearance::Light, Appearance::Dark] {
        owner.set(appearance);

        for row in 0..32 {
            popup.handle_cursor_moved(Point::new(12.0, row as f32));
            popup.cursor_icon();
            popup.popup_height();

            popup.handle_mouse_wheel(
                &MouseScrollDelta::PixelDelta(PhysicalPosition::new(0.0, 0.0)),
                TouchPhase::Moved,
                ScrollSource::Unknown,
            );

            pixels(&mut popup, &fonts)?;
        }
    }

    assert_eq!(popup.measured_rows.get(), measured);
    assert_eq!(popup.painted_rows.get(), painted);
    assert_eq!(popup.request.selected, Some(popup.request.items.len() - 1));
    Ok(())
}

#[test]
fn scrolling_only_retains_visible_paragraphs_and_keeps_navigation_and_commit() -> GuiResult<()> {
    let fonts = FontContext::new(FontMgr::new());

    let mut popup = DropdownPopup::new(
        catalog_request(),
        Some(fonts.clone()),
        LiveAppearance::new(Appearance::Dark).reader(),
    );

    pixels(&mut popup, &fonts)?;
    let measured = popup.measured_rows.get();
    let selected = popup.request.selected;

    for index in (0..popup.request.items.len()).step_by(7) {
        popup.scroll_to_item(index);
        let before = popup.painted_rows.get();
        pixels(&mut popup, &fonts)?;
        // One partial row at each edge can add one to the nominal row limit.
        let limit = DropdownPopup::MAX_VISIBLE_ITEMS + 1;
        assert!(popup.cache.visible_paragraphs.retained_rows() <= limit);
        assert!(popup.painted_rows.get() - before <= limit);
        let metrics = popup.metrics();
        let row = popup.item_rect_with_metrics(index, WIDTH, &metrics);
        assert!(row.top >= 0.0 && row.bottom <= metrics.viewport_height);

        assert_eq!(
            popup.hit_test(WIDTH, Point::new(1.0, row.center_y())),
            Some(index)
        );

        assert_eq!(popup.request.selected, selected);
    }

    assert_eq!(popup.measured_rows.get(), measured);
    assert!(popup.move_active(RowDirection::Previous));
    assert_eq!(popup.commit_active_selection(), selected.map(|row| row - 1));
    Ok(())
}

#[test]
fn suggestion_lists_reuse_scrolling_and_return_the_captured_action_index() -> GuiResult<()> {
    let fonts = FontContext::new(FontMgr::new());
    let mut input = catalog_request();
    input.selected = None;
    let last = input.items.len() - 1;

    let mut popup = DropdownPopup::suggestions(
        input,
        Some(fonts.clone()),
        LiveAppearance::new(Appearance::Dark).reader(),
    );

    assert!(popup.active_index.is_none());
    assert!(popup.scrollbar_layout(WIDTH).is_some());

    // A pixel delta scrolls at once on every platform; whole wheel notches
    // may glide over later frames instead (covered below).
    assert!(
        popup
            .handle_mouse_wheel(
                &MouseScrollDelta::PixelDelta(PhysicalPosition::new(0.0, -90.0)),
                TouchPhase::Moved,
                ScrollSource::Unknown,
            )
            .redraw_popup
    );

    assert!(popup.scroll_offset > 0.0);
    popup.active_index = Some(last);
    popup.scroll_to_item(last);
    pixels(&mut popup, &fonts)?;
    let row = popup.item_rect_with_metrics(last, WIDTH, &popup.metrics());
    assert!(row.top >= 0.0 && row.bottom <= popup.metrics().viewport_height);
    popup.handle_cursor_moved(Point::new(1.0, row.center_y()));
    let press = popup.handle_mouse_input(ElementState::Pressed, MouseButton::Left);
    assert!(press.result.is_none() && !press.should_close());
    let update = popup.handle_mouse_input(ElementState::Released, MouseButton::Left);
    assert_matches!(update.result, Some(PopupValue::Suggestion(index)) if index == last);
    assert!(update.redraw_owner && update.close != crate::popup::PopupClose::None);
    Ok(())
}

#[test]
fn paint_size_and_font_changes_invalidate_only_their_cache_and_keep_input_geometry() -> GuiResult<()>
{
    let fonts = FontContext::new(FontMgr::new());
    let other_fonts = FontContext::new(fonts.manager().clone());

    let mut popup = DropdownPopup::new(
        request("wrapped words repeated across a long row"),
        Some(fonts.clone()),
        LiveAppearance::new(Appearance::Dark).reader(),
    );

    let original = pixels(&mut popup, &fonts)?;
    let height = popup.popup_height() as f32;
    let scroll = popup.scroll_offset;
    let initial_measurements = popup.measured_rows.get();
    // This simulates native width rounding without changing the opening request.
    let wider = WIDTH + 1.0;
    let mut surface = surfaces::raster_n32_premul((wider as i32, height as i32)).unwrap();
    // Use the same pointer state for the baseline and all subsequent paints
    // so this test isolates width and font invalidation from a color change.
    popup.handle_cursor_moved(Point::new(1.0, 1.0));
    popup.render(surface.canvas(), &fonts, wider, height, false, POPUP_CHROME)?;
    assert!(popup.measured_rows.get() > initial_measurements);
    let widened_measurements = popup.measured_rows.get();
    let widened_paint = popup.painted_rows.get();

    for _ in 0..3 {
        assert_eq!(popup.popup_height(), f64::from(height));
        popup.handle_cursor_moved(Point::new(1.0, 1.0));
        popup.render(
            surface.canvas(),
            &fonts.clone(),
            wider,
            height,
            false,
            POPUP_CHROME,
        )?;
    }

    assert_eq!(popup.measured_rows.get(), widened_measurements);
    assert_eq!(popup.painted_rows.get(), widened_paint);
    assert_eq!(popup.scroll_offset, scroll);
    popup.render(
        surface.canvas(),
        &other_fonts,
        wider,
        height,
        false,
        POPUP_CHROME,
    )?;
    assert!(popup.measured_rows.get() > widened_measurements);
    assert!(popup.painted_rows.get() > widened_paint);
    // Restore interaction state before comparing the same captured row paint.
    popup.hovered_index = None;
    popup.active_index = popup.request.selected;
    assert_eq!(pixels(&mut popup, &fonts)?, original);
    assert_eq!(popup.scroll_offset, scroll);
    Ok(())
}

#[test]
fn visible_row_range_matches_clipping_for_empty_short_and_wrapped_catalogs() {
    let fonts = FontContext::new(FontMgr::new());

    for count in [0, 1, 10, 12] {
        let mut input = request("wrapped words repeated across a long row");
        input.items.truncate(count);
        input.selected = count.checked_sub(1);

        let popup = DropdownPopup::new(
            input,
            Some(fonts.clone()),
            LiveAppearance::new(Appearance::Dark).reader(),
        );

        let metrics = popup.metrics();
        let max = (metrics.total_height - metrics.viewport_height).max(0.0);

        for offset in [0.0, 1.0, max * 0.5, max] {
            let expected: Vec<_> = metrics
                .item_tops
                .iter()
                .zip(&metrics.item_heights)
                .enumerate()
                .filter_map(|(index, (top, height))| {
                    (*top + *height > offset && *top < offset + metrics.viewport_height)
                        .then_some(index)
                })
                .collect();

            assert_eq!(
                metrics
                    .visible_rows(offset, metrics.viewport_height)
                    .collect::<Vec<_>>(),
                expected
            );
        }
    }
}

#[test]
fn wheel_glides_animate_through_frames_and_keyboard_reveals_cancel_them() {
    use crate::popup::content::PopupContent;
    use std::time::{Duration, Instant};

    let fonts = FontContext::new(FontMgr::new());
    let mut input = catalog_request();
    input.selected = None;
    let mut popup = DropdownPopup::suggestions(
        input,
        Some(fonts),
        LiveAppearance::new(Appearance::Dark).reader(),
    );
    assert!(!popup.frame_request().animation);

    // A queued notch makes the popup animate until its glide settles; the
    // runner paints each of those frames after `admitted_frame`.
    let max = popup.max_scroll_offset();
    popup.glide.push(60.0, popup.scroll_offset, max);
    assert!(popup.frame_request().animation);
    let start = Instant::now();
    popup.advance_glide(start);
    popup.advance_glide(start + Duration::from_millis(100));
    let halfway = popup.scroll_offset;
    assert!(halfway > 0.0 && halfway < 60.0, "{halfway}");
    popup.advance_glide(start + Duration::from_secs(1));
    assert_eq!(popup.scroll_offset, 60.0_f32.min(max));
    assert!(!popup.frame_request().animation);

    // Revealing a selected row is an explicit move: it stops a glide.
    popup.glide.push(60.0, popup.scroll_offset, max);
    popup.scroll_to_item(0);
    assert!(!popup.frame_request().animation);
    assert_eq!(popup.scroll_offset, 0.0);
}

#[test]
fn a_glide_moves_hover_to_the_row_under_a_still_pointer() {
    use std::time::{Duration, Instant};

    let fonts = FontContext::new(FontMgr::new());
    let mut input = catalog_request();
    input.selected = None;
    let mut popup = DropdownPopup::suggestions(
        input,
        Some(fonts),
        LiveAppearance::new(Appearance::Dark).reader(),
    );

    // The pointer rests over the first row while the list glides past it.
    let width = popup.request.anchor.rect.width();
    let row = popup.item_rect_with_metrics(0, width, &popup.metrics());
    let pointer = Point::new(1.0, row.center_y());
    popup.handle_cursor_moved(pointer);
    assert_eq!(popup.hovered_index, Some(0));

    let tree = |popup: &DropdownPopup, scale| {
        let mut builder = crate::AccessibilityBuilder::new("", Rect::from_wh(width, 200.0));
        let nodes = popup.accessibility_nodes(&mut builder);
        builder.finish(nodes).into_physical_parts(scale).0
    };
    let before = tree(&popup, 1.0);

    // Catalog rows may wrap, so glide by twice the first row's own height.
    let rows = 2.0 * row.height();
    assert!(popup.max_scroll_offset() >= rows);
    popup
        .glide
        .push(rows, popup.scroll_offset, popup.max_scroll_offset());
    let start = Instant::now();
    popup.advance_glide(start);
    popup.advance_glide(start + Duration::from_secs(1));

    // The highlight is on whatever row is now under the pointer, not the one
    // that scrolled away.
    let expected = popup.hit_test(width, pointer);
    assert_ne!(expected, Some(0));
    assert_eq!(popup.hovered_index, expected);
    assert_eq!(popup.active_index, expected);
    let after = tree(&popup, 1.0);
    assert_ne!(before.focus, after.focus);
    assert!(
        after
            .nodes
            .iter()
            .all(|(_, node)| node.is_selected() != Some(true))
    );
    let scaled = tree(&popup, 2.0);
    // Publication scales the root transform, preserving local geometry and
    // action identities throughout the option tree.
    assert_eq!(
        scaled.nodes[0].1.transform(),
        Some(&crate::accesskit::Affine::scale(2.0))
    );
    assert_eq!(scaled.nodes[1..], after.nodes[1..]);
    assert_eq!(scaled.focus, after.focus);
}

#[test]
fn browsing_focuses_an_option_and_only_activation_changes_the_committed_choice() {
    use crate::{
        AccessibilityBuilder, PopupValue,
        accesskit::{Action, ActionRequest, Role, TreeId},
    };

    let mut popup = DropdownPopup::new(
        request("fixture.row"),
        None,
        LiveAppearance::new(Appearance::Dark).reader(),
    );
    let tree = |popup: &DropdownPopup| {
        let mut builder = AccessibilityBuilder::new("", Rect::from_wh(WIDTH, 200.0));
        let children = popup.accessibility_nodes(&mut builder);
        builder.finish(children).into_parts()
    };

    let (update, paths) = tree(&popup);
    let options: Vec<_> = update
        .nodes
        .iter()
        .filter(|(_, node)| node.role() == Role::ListBoxOption)
        .collect();
    assert_eq!(options.len(), ITEM_COUNT);
    // The initially selected row is the active one.
    let active = ITEM_COUNT - 1;
    let (active_id, active_node) = options
        .iter()
        .find(|(id, _)| paths[id] == [active])
        .unwrap();
    assert_eq!(active_node.is_selected(), Some(true));
    assert_eq!(update.focus, *active_id);

    let request = |action, index: usize| {
        let target_node = *paths.iter().find(|(_, path)| **path == [index]).unwrap().0;
        ActionRequest {
            action,
            target_tree: TreeId::ROOT,
            target_node,
            data: None,
        }
    };

    // Focusing another option makes it the active row, scrolled into view.
    assert!(
        popup
            .handle_accessibility_request(&[0], &request(Action::Focus, 0))
            .redraw_popup
    );
    assert_eq!(popup.active_index, Some(0));
    assert_eq!(popup.scroll_offset, 0.0);

    let (browsed, _) = tree(&popup);
    assert_eq!(browsed.focus, request(Action::Focus, 0).target_node);
    assert_eq!(
        browsed
            .nodes
            .iter()
            .find(|(id, _)| *id == browsed.focus)
            .unwrap()
            .1
            .is_selected(),
        Some(false)
    );
    assert_eq!(
        browsed
            .nodes
            .iter()
            .find(|(id, _)| id == active_id)
            .unwrap()
            .1
            .is_selected(),
        Some(true)
    );

    // Choosing it closes the list with it, as clicking does.
    let update = popup.handle_accessibility_request(&[0], &request(Action::Click, 0));
    assert!(update.should_close());
    assert_eq!(update.result, Some(PopupValue::Dropdown(0)));
}

#[test]
fn dropdown_and_suggestion_thumbs_highlight_on_entry_and_clear_on_exit() -> GuiResult<()> {
    let fonts = FontContext::new(FontMgr::new());
    for appearance in [Appearance::Light, Appearance::Dark] {
        let reader = LiveAppearance::new(appearance).reader();
        for mut popup in [
            DropdownPopup::new(request("row"), Some(fonts.clone()), reader.clone()),
            DropdownPopup::suggestions(request("row"), Some(fonts.clone()), reader.clone()),
        ] {
            let resting = pixels(&mut popup, &fonts)?;
            let bar = popup.scrollbar_layout(WIDTH).unwrap();
            let thumb = bar.painted_thumb().center();
            let empty_track = Point::new(thumb.x, bar.track_rect.top + 1.0);
            assert!(!bar.painted_thumb().contains(empty_track));
            assert!(!popup.handle_cursor_moved(empty_track).redraw_popup);
            assert_eq!(popup.cursor_icon(), CursorIcon::Default);
            assert_eq!(pixels(&mut popup, &fonts)?, resting);
            assert!(popup.handle_cursor_moved(thumb).redraw_popup);
            assert!(!popup.handle_cursor_moved(thumb).redraw_popup);
            let highlighted = pixels(&mut popup, &fonts)?;
            let pixel = (thumb.y as usize * WIDTH as usize + thumb.x as usize) * 4;
            assert_ne!(resting[pixel..pixel + 4], highlighted[pixel..pixel + 4]);
            assert!(popup.handle_cursor_left().redraw_popup);
            assert_eq!(pixels(&mut popup, &fonts)?, resting);
            assert!(!popup.handle_cursor_left().redraw_popup);

            popup.handle_cursor_moved(thumb);
            popup.handle_mouse_input(ElementState::Pressed, MouseButton::Left);
            popup.handle_cursor_left();
            assert_eq!(pixels(&mut popup, &fonts)?, highlighted);
            let release = popup.handle_mouse_input(ElementState::Released, MouseButton::Left);
            assert!(release.redraw_popup && release.result.is_none());
            assert_eq!(pixels(&mut popup, &fonts)?, resting);
        }
    }
    Ok(())
}

#[test]
fn a_dropdown_thumb_can_be_grabbed_without_a_preceding_motion_event() {
    let mut popup = DropdownPopup::new(
        request("row"),
        None,
        LiveAppearance::new(Appearance::Dark).reader(),
    );
    let bar = popup.scrollbar_layout(WIDTH).unwrap();
    assert!(popup.cursor_position.is_none());

    // Through the popup's input, so the position a mouse event carries is
    // what the grab uses.
    let update = primary(
        &mut popup,
        ElementState::Pressed,
        bar.painted_thumb().center(),
    );
    assert!(popup.scrollbar_drag_thumb_offset_y.is_some() && update.redraw_popup);
    let update = primary(
        &mut popup,
        ElementState::Released,
        Point::new(bar.track_rect.center_x(), bar.track_rect.top),
    );
    assert_eq!(popup.scroll_offset, 0.0);
    assert!(popup.scrollbar_drag_thumb_offset_y.is_none() && update.result.is_none());
}

/// A primary button event at `position`, delivered as the runner does.
fn primary(popup: &mut DropdownPopup, state: ElementState, position: Point) -> PopupUpdate {
    let window = Window::for_widget_test();
    popup.input(Input::Widget(Event::MouseInput {
        state,
        button: MouseButton::Left,
        position: Some(position),
        window: &window,
        click_settings: ClickSettings::SINGLE,
    }))
}

#[test]
fn popup_rows_keep_their_configured_padding_and_text_width_across_overflow() {
    let fonts = FontContext::new(FontMgr::new());
    let owner = LiveAppearance::new(Appearance::Dark);
    let mut request = request("some words that wrap at the edge");
    let padding = 2.0;
    request.style.popup_item_padding_x = padding;
    request.items.truncate(1);
    request.selected = Some(0);
    let short = DropdownPopup::new(request.clone(), Some(fonts.clone()), owner.reader());
    assert!(short.scrollbar_layout(WIDTH).is_none());
    request
        .items
        .resize(DropdownPopup::MAX_VISIBLE_ITEMS + 1, String::from("row"));
    let long = DropdownPopup::new(request, Some(fonts), owner.reader());
    let track = long.scrollbar_layout(WIDTH).unwrap().track_rect;
    let row = long.row_layout(WIDTH);
    assert_eq!(short.row_layout(WIDTH).label_left, row.label_left);
    assert_eq!(short.row_layout(WIDTH).label_width, row.label_width);
    assert_eq!(
        short.metrics().item_heights[0],
        long.metrics().item_heights[0]
    );
    assert!(row.label_left + row.label_width <= track.left);
    assert_eq!(row.label_left, padding);
    assert_eq!(long.measured_rows.get(), long.request.items.len());
}

#[test]
fn the_active_row_uses_a_plain_highlight_in_dropdowns_and_suggestions() -> GuiResult<()> {
    let fonts = FontContext::new(FontMgr::new());
    let owner = LiveAppearance::new(Appearance::Dark);
    // An empty label isolates the selection paint. Use a middle row to keep
    // the popup's rounded corners and any scrollbar outside the sample.
    let mut request = request("");
    request.items.truncate(3);
    request.selected = Some(1);
    request.style.colors.popup_selected_fill = Color::BLUE;
    request.style.colors.indicator = Color::MAGENTA;

    for mut popup in [
        DropdownPopup::new(request.clone(), Some(fonts.clone()), owner.reader()),
        DropdownPopup::suggestions(request, Some(fonts.clone()), owner.reader()),
    ] {
        let row = popup.item_rect_with_metrics(1, WIDTH, &popup.metrics());
        let pixels = pixels(&mut popup, &fonts)?;
        let y = row.center_y() as usize;
        for x in 1..WIDTH as usize - 1 {
            let offset = (y * WIDTH as usize + x) * 4;
            assert_eq!(&pixels[offset..offset + 4], &[0, 0, 255, 255], "at x={x}");
        }
    }
    Ok(())
}
