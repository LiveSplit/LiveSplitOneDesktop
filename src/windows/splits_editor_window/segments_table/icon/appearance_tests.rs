//! Empty, explicit and inherited icon-cell paint with captured caller appearance.
//!
//! Fixtures own CPU images/fonts and shared semantic popup targets. They exercise
//! construction, alpha and pointer refresh without opening a chooser or native
//! menu; appearance changes must not alter image geometry or publication state.

use crate::{
    localization::LiveLanguage,
    windows::{
        EditorControls,
        splits_editor_window::{
            segments::EditorRowTarget,
            segments_table::{
                SegmentRowControls,
                appearance_tests::{draw, layout, pixel},
                icon::SegmentIconCellWidget,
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
            let build = |captured| {
                SegmentIconCellWidget::new(
                    EditorRowTarget::Group(1),
                    has_icon.then(|| image.clone()),
                    explicit,
                    SegmentRowControls {
                        controls: EditorControls::for_tests(),
                        menu: PopupMenuHandle::new(Vec::new()),
                        source: PopupSourceId::new(),
                        row: target.clone(),
                    },
                    language.reader(),
                    captured,
                )
            };

            let mut cell = build(owner.get());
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
                assert!(cell.index == EditorRowTarget::Group(1));
                assert_eq!(cell.has_icon, has_icon);
                assert_eq!(cell.has_explicit_icon, explicit);
                assert!(Rc::ptr_eq(&cell.popup_row, &target));
                assert!(*target.borrow() == Some(EditorRowTarget::Segment(3)));
                assert_eq!(cell.rect, bounds);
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
