//! Empty, explicit and inherited icon-cell paint with captured caller appearance.
//!
//! Fixtures own CPU images/fonts and shared semantic popup targets. They exercise
//! construction, alpha and pointer refresh without opening a chooser or native
//! menu; appearance changes must not alter image geometry or publication state.

use crate::{
    localization::LiveLanguage,
    ui::{
        editor_controls::EditorControls,
        windows::editors::splits::{
            segments::{EditorRowTarget, build_segment_icon_menu_entries},
            segments_table::{
                SegmentRowControls,
                appearance_tests::{draw, layout, pixel},
                icon::icon_cell,
            },
        },
    },
};
use livesplit_core::Lang;
use livesplit_gui::{
    FontContext, FrameRequest, PopupSourceId,
    graphics::{Color, Rect, surfaces, text::FontMgr},
    input::CursorIcon,
    theme::{Appearance, LiveAppearance},
    widgets::{Event, PopupMenuHandle, Widget},
};
use std::{cell::RefCell, rc::Rc};

#[test]
fn icon_cells_keep_empty_explicit_and_inherited_geometry_alpha_and_targets_across_palettes() {
    let fonts = FontContext::new(FontMgr::new());
    let language = LiveLanguage::new(Lang::Japanese);
    let mut image = surfaces::raster_n32_premul((8, 8)).expect("the tiny CPU icon allocates");
    image.canvas().clear(Color::RED);
    let image = image.image_snapshot();
    let target = Rc::new(RefCell::new(Some(EditorRowTarget::Segment(3))));
    let mut owner = LiveAppearance::new(Appearance::Dark);

    for has_icon in [false, true] {
        for explicit in [false, true] {
            let menu = PopupMenuHandle::new(Vec::new());
            let build = |captured| {
                icon_cell(
                    EditorRowTarget::Group(1),
                    has_icon.then(|| image.clone()),
                    explicit,
                    SegmentRowControls {
                        controls: EditorControls::for_tests(),
                        menu: menu.clone(),
                        source: PopupSourceId::new(),
                        row: target.clone(),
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
                owner.set(appearance);
                assert_eq!(draw(&mut cell, &fonts), captured);
                let mut rebuilt = build(owner.get());
                layout(&mut rebuilt, &fonts, bounds);
                assert_eq!(draw(&mut rebuilt, &fonts), captured);
                // Paint must leave the old target alone. An actual opening prepares
                // entries and publishes this cell's target before the popup is shown.
                assert!(*target.borrow() == Some(EditorRowTarget::Segment(3)));
                cell.prepare_menu();
                assert!(*target.borrow() == Some(EditorRowTarget::Group(1)));
                assert!(
                    menu.entries() == build_segment_icon_menu_entries(explicit, Lang::Japanese)
                );
                *target.borrow_mut() = Some(EditorRowTarget::Segment(3));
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
