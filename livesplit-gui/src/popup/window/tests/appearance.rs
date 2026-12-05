//! CPU menu painting through the runtime's explicit popup paint boundary.
//!
//! Requests use opaque owner identity only; no fixture opens a window, initializes
//! a clipboard or publishes effects. Paint inputs must follow their owner while
//! keeping content, identity, dimensions and restore behavior.

use crate::{
    appearance::theme::{Appearance, AppearanceHandle, LiveAppearance},
    graphics::{AlphaType, ColorType, ImageInfo, Point, icons::PLUS_ICON, surfaces, text::FontMgr},
    popup::{
        commands::{PopupCommandQueue, PopupOpen},
        window::*,
    },
    text::editor::{TextInputContextMenuLabelsHandle, test_context_menu_labels},
    widgets::{MenuToggleSide, PopupMenuButton, PopupMenuEntry, PopupMenuInitialSelection},
};
use std::io;
// The custom text menu exists only with the portable editing engine.
#[cfg(not(native_text))]
use crate::{
    text::editor::{TextInputContextMenuLabels, TextInputContextMenuState},
    widgets::overlays::text_menu::TextInputContextMenuPopupRequest,
};

// Logical pixels: enough width for a two-button grid and the usual text gutter.
const POPUP_WIDTH: f64 = 240.0;
// Safe opaque identity only; never attached to a native window or used through FFI.
const OWNER_TOKEN: usize = 1;

fn menu(is_submenu: bool) -> PopupWindow {
    let entries = vec![
        PopupMenuEntry::header("fixture.header"),
        PopupMenuEntry::action(1, "fixture.action")
            .with_icon(&PLUS_ICON)
            .with_active(true)
            .with_dirty(true),
        PopupMenuEntry::disabled_action(2, "fixture.disabled"),
        PopupMenuEntry::submenu("fixture.submenu", []).with_dirty(true),
        PopupMenuEntry::Separator,
        PopupMenuEntry::toggle(3, "fixture.left", 4, "fixture.right", MenuToggleSide::Right),
        PopupMenuEntry::button_grid(
            2,
            [
                PopupMenuButton::action(5, &PLUS_ICON, "fixture.action", ""),
                PopupMenuButton::disabled_action(6, &PLUS_ICON, "fixture.action", ""),
            ],
        ),
    ];
    PopupWindow::menu(
        PopupSourceId::new(),
        WindowId::from_raw(OWNER_TOKEN),
        PopupMenuPopupRequest {
            entries,
            anchor: if is_submenu {
                PopupAnchor::Beside(Rect::from_wh(200.0, 30.0))
            } else {
                PopupAnchor::Point(Point::default())
            },
            screen_position: PhysicalPosition::new(0, 0),
            logical_width: POPUP_WIDTH,
            max_logical_height: None,
            initial_selection: PopupMenuInitialSelection::None,
        },
        None,
        LiveAppearance::new(Appearance::Dark).reader(),
        // Painting cannot publish requests; this fixture needs no live consumer.
        PopupCommandQueue::new().producer(),
        false,
    )
}

#[cfg(not(native_text))]
fn text_menu() -> PopupWindow {
    PopupWindow::text_input_context_menu(
        PopupSourceId::new(),
        WindowId::from_raw(OWNER_TOKEN),
        TextInputContextMenuPopup::new(TextInputContextMenuPopupRequest {
            initial_selection: PopupMenuInitialSelection::None,
            state: TextInputContextMenuState {
                can_undo: true,
                can_redo: false,
                can_cut: false,
                can_copy: true,
                can_paste: true,
                can_delete: false,
                can_select_all: true,
            },
            position: Point::new(0.0, 0.0),
            screen_position: PhysicalPosition::new(0, 0),
            logical_width: POPUP_WIDTH,
        }),
    )
}

fn pixels(
    popup: &mut PopupWindow,
    fonts: &FontContext,
    appearance: &AppearanceHandle,
    labels: &TextInputContextMenuLabelsHandle,
) -> GuiResult<Vec<u8>> {
    let size = popup.kind.content().logical_size();
    let width = size.width.ceil() as i32;
    let height = size.height.ceil() as i32;
    let mut surface = surfaces::raster_n32_premul((width, height))
        .ok_or_else(|| io::Error::other("popup paint fixture allocation failed"))?;
    popup.render(
        surface.canvas(),
        fonts,
        size.width as f32,
        size.height as f32,
        false,
        PopupPaintInputs {
            chrome: crate::platform::window::popup::POPUP_CHROME,
            appearance: appearance.get(),
            material: false,
            text_input_menu_labels: labels,
        },
    )?;

    let info = ImageInfo::new((width, height), ColorType::RGBA8888, AlphaType::Premul);

    let row_bytes = width as usize * 4;
    let mut pixels = vec![0; row_bytes * height as usize];

    if !surface
        .canvas()
        .read_pixels(&info, &mut pixels, row_bytes, (0, 0))
    {
        return Err(io::Error::other("popup paint fixture readback failed").into());
    }

    Ok(pixels)
}

#[test]
fn menu_and_submenu_paint_follow_their_owner_without_replacing_content() -> GuiResult<()> {
    let fonts = FontContext::new(FontMgr::new());
    let labels = test_context_menu_labels();
    let mut owner = LiveAppearance::new(Appearance::Dark);
    let reader = owner.reader();
    let independent = LiveAppearance::new(Appearance::Dark);

    for is_submenu in [false, true] {
        let mut existing = menu(is_submenu);
        let size = existing.kind.content().logical_size();
        let source = existing.source_id.clone();
        let before = pixels(&mut existing, &fonts, &reader, &labels)?;
        owner.set(Appearance::Light);
        let preview = pixels(&mut existing, &fonts, &reader, &labels)?;
        assert_ne!(before, preview);

        assert_eq!(
            preview,
            pixels(&mut menu(is_submenu), &fonts, &reader, &labels)?
        );

        assert_eq!(
            before,
            pixels(&mut existing, &fonts, &independent.reader(), &labels)?
        );

        assert_eq!(existing.kind.content().logical_size(), size);
        assert!(existing.source_matches(&source));
        let PopupKind::Menu(content) = &existing.kind else {
            unreachable!()
        };

        let PopupKind::Menu(expected) = menu(is_submenu).kind else {
            unreachable!()
        };

        assert!(content.request.entries == expected.request.entries);
        owner.set(Appearance::Dark);
        assert_eq!(before, pixels(&mut existing, &fonts, &reader, &labels)?);
    }

    Ok(())
}

#[cfg(not(native_text))]
#[test]
fn text_menu_paint_uses_live_labels_and_appearance_for_existing_and_future_menus() -> GuiResult<()>
{
    let fonts = FontContext::new(FontMgr::new());
    let mut owner = LiveAppearance::new(Appearance::Dark);
    let reader = owner.reader();
    let labels = test_context_menu_labels();
    let original = labels.snapshot();
    let mut existing = text_menu();
    let size = existing.kind.content().logical_size();
    let before = pixels(&mut existing, &fonts, &reader, &labels)?;
    owner.set(Appearance::Light);
    let theme_only = pixels(&mut existing, &fonts, &reader, &labels)?;
    assert_ne!(before, theme_only);
    labels.set(TextInputContextMenuLabels {
        undo: "u".into(),
        redo: "r".into(),
        cut: "1".into(),
        copy: "2".into(),
        paste: "3".into(),
        delete: "4".into(),
        select_all: "5".into(),
    });
    let preview = pixels(&mut existing, &fonts, &reader, &labels)?;
    assert_ne!(theme_only, preview);
    assert_eq!(preview, pixels(&mut text_menu(), &fonts, &reader, &labels)?);

    assert_eq!(
        before,
        pixels(
            &mut existing,
            &fonts,
            &LiveAppearance::new(Appearance::Dark).reader(),
            &test_context_menu_labels()
        )?
    );

    assert_eq!(existing.kind.content().logical_size(), size);
    labels.set((*original).clone());
    assert_eq!(theme_only, pixels(&mut existing, &fonts, &reader, &labels)?);
    owner.set(Appearance::Dark);
    assert_eq!(before, pixels(&mut existing, &fonts, &reader, &labels)?);
    Ok(())
}

fn dropdown_open(source_id: PopupSourceId) -> PopupOpen {
    // Twelve rows overflow the ten-row viewport, making the live scrollbar
    // input observable independently from the captured row request styling.
    const ITEM_COUNT: usize = 12;
    let items = vec![String::from("fixture.row"); ITEM_COUNT];
    PopupOpen::Dropdown {
        source_id,
        owner_window_id: WindowId::from_raw(OWNER_TOKEN),
        request: Box::new(DropdownPopupRequest {
            hints: Default::default(),
            style: Appearance::Dark.dropdown_style(),
            items,
            selected: Some(ITEM_COUNT - 1),
            anchor: RectAnchor {
                rect: Rect::from_xywh(0.0, 0.0, POPUP_WIDTH as f32, 24.0),
                screen_position: PhysicalPosition::new(0, 0),
            },
        }),
    }
}

#[test]
fn typed_dropdown_open_binds_the_consumers_live_reader_before_initial_layout() -> GuiResult<()> {
    let fonts = FontContext::new(FontMgr::new());
    let labels = test_context_menu_labels();
    let mut owner = LiveAppearance::new(Appearance::Dark);
    let reader = owner.reader();
    let source = PopupSourceId::new();
    let queued = dropdown_open(source.clone());
    owner.set(Appearance::Light);
    let mut existing = queued.into_popup(&fonts, &reader, true);
    // Dropdown input/geometry paths use their construction-bound reader, not the
    // separate paint-only value supplied for other kinds at this boundary.
    let paint_only = LiveAppearance::new(Appearance::Dark).reader();
    let light = pixels(&mut existing, &fonts, &paint_only, &labels)?;
    let size = existing.kind.content().logical_size();
    let mut newly_opened = dropdown_open(PopupSourceId::new()).into_popup(&fonts, &reader, true);

    assert_eq!(
        light,
        pixels(&mut newly_opened, &fonts, &paint_only, &labels)?
    );

    owner.set(Appearance::Dark);
    let dark = pixels(&mut existing, &fonts, &paint_only, &labels)?;
    assert_ne!(light, dark);
    assert_eq!(existing.kind.content().logical_size(), size);
    assert!(existing.source_matches(&source));
    assert_eq!(existing.owner_window_id(), WindowId::from_raw(OWNER_TOKEN));
    let PopupKind::Dropdown(content) = &existing.kind else {
        unreachable!()
    };

    assert_eq!(
        content.request().style.colors.popup_fill,
        Appearance::Dark.dropdown_style().colors.popup_fill
    );

    assert_eq!(
        content.request().selected,
        Some(content.request().items.len() - 1)
    );

    owner.set(Appearance::Light);
    assert_eq!(light, pixels(&mut existing, &fonts, &paint_only, &labels)?);
    Ok(())
}
