//! Empty, explicit and inherited icon-cell paint with captured caller appearance.
//!
//! Fixtures own CPU images/fonts and shared semantic popup targets. They exercise
//! construction, alpha and pointer refresh without opening a chooser or native
//! menu; appearance changes must not alter image geometry or publication state.

use crate::{
    localization::LiveLanguage,
    ui::{
        editor_controls::EditorControls,
        windows::editors::splits::segments::{
            EditorRowTarget, SegmentIconMenu, SegmentIconMenuAction,
            build_segment_icon_menu_entries,
            table::{
                SegmentRowControls,
                appearance_tests::{draw, layout, pixel},
                icon::icon_cell,
            },
        },
    },
};
use livesplit_core::Lang;
use livesplit_gui::{
    FontContext, FrameRequest, PopupResult, PopupValue,
    graphics::{Color, Rect, surfaces, text::FontMgr},
    input::CursorIcon,
    theme::{Appearance, LiveAppearance},
    widgets::{Event, Widget},
};

#[test]
fn icon_cells_keep_empty_explicit_and_inherited_geometry_alpha_and_targets_across_palettes() {
    let fonts = FontContext::new(FontMgr::new());
    let language = LiveLanguage::new(Lang::Japanese);
    let mut image = surfaces::raster_n32_premul((8, 8)).expect("the tiny CPU icon allocates");
    image.canvas().clear(Color::RED);
    let image = image.image_snapshot();
    let mut owner = LiveAppearance::new(Appearance::Dark);

    for has_icon in [false, true] {
        for explicit in [false, true] {
            let menu = SegmentIconMenu::new();
            let sibling = EditorRowTarget::Segment(3);
            let sibling_source = menu.source_for(sibling);
            let build = |captured| {
                icon_cell(
                    EditorRowTarget::Group(1),
                    has_icon.then(|| image.clone()),
                    explicit,
                    SegmentRowControls {
                        controls: EditorControls::for_tests(),
                        menu: menu.clone(),
                    },
                    language.reader(),
                    captured,
                )
            };

            let initial = owner.get();
            let mut cell = build(initial);
            let bounds = Rect::from_wh(52.0, 30.0);
            layout(&mut cell, &fonts, bounds);
            let captured = draw(&mut cell, &fonts);

            assert_eq!(
                pixel(&captured, 26, 15),
                if !has_icon {
                    &[0, 0, 0, 0]
                } else if explicit {
                    &[255, 0, 0, 255]
                } else {
                    &[128, 0, 0, 128]
                }
            );

            for appearance in [Appearance::Light, Appearance::Dark] {
                menu.prepare(sibling, &sibling_source, true, Lang::Japanese);
                owner.set(appearance);
                assert_eq!(draw(&mut cell, &fonts), captured);
                let mut rebuilt = build(owner.get());
                layout(&mut rebuilt, &fonts, bounds);
                assert_eq!(draw(&mut rebuilt, &fonts), captured);
                // Paint must leave the old target alone. An actual opening prepares
                // entries and publishes this cell's target before the popup is shown.
                let result = |source| {
                    PopupResult::new(
                        source,
                        PopupValue::Menu(SegmentIconMenuAction::SetIcon.id()),
                    )
                };
                assert!(matches!(
                    menu.action(&result(sibling_source.clone())),
                    Some((_, EditorRowTarget::Segment(3)))
                ));
                cell.prepare_menu();
                let source = menu.source_for(EditorRowTarget::Group(1));
                assert!(menu.action(&result(sibling_source.clone())).is_none());
                assert!(matches!(
                    menu.action(&result(source)),
                    Some((_, EditorRowTarget::Group(1)))
                ));
                assert!(
                    menu.handle.entries()
                        == build_segment_icon_menu_entries(explicit, Lang::Japanese)
                );
                assert!(cell.focus_first());
                let outset = initial.button_style().focus_outset;
                assert_eq!(
                    cell.focused_rect(),
                    Some(bounds.with_outset((outset, outset)))
                );
                cell.clear_focus();
                let update = cell.handle_event(Event::PointerPosition {
                    position: bounds.center(),
                });
                assert!(update.message.is_none());
                assert_eq!(cell.cursor_icon(), CursorIcon::Pointer);
                assert!(cell.handle_event(Event::CursorLeft).message.is_none());
                assert_eq!(cell.cursor_icon(), CursorIcon::Default);
                assert_eq!(cell.frame_request(), FrameRequest::default());
            }
        }
    }
}
