//! CPU evidence that menu keyboard targets are visible before any further input.
//!
//! The fixture supplies text and fonts, opens no window and pins no font pixels.
//! Painting focus may change only the targeted control in either appearance.

use super::*;
use crate::{
    PopupCommandQueue,
    popup_runtime::menu::tests::{grid_menu, key, toggle_menu},
};
use skia_safe::{AlphaType, ColorType, FontMgr, ImageInfo, surfaces};
use winit::keyboard::NamedKey;

// Logical width matching the menu fixture. Readback uses packed RGBA bytes.
const WIDTH: usize = 240;
const PIXEL_BYTES: usize = 4;

fn pixels(menu: &mut MenuPopup, fonts: &FontContext, appearance: theme::Appearance) -> Vec<u8> {
    let height = menu.popup_height().ceil() as usize;
    let mut surface = surfaces::raster_n32_premul((WIDTH as i32, height as i32)).unwrap();
    let canvas = surface.canvas();
    menu.render(canvas, fonts, WIDTH as f32, height as f32, appearance)
        .unwrap();
    let info = ImageInfo::new(
        (WIDTH as i32, height as i32),
        ColorType::RGBA8888,
        AlphaType::Premul,
        None,
    );
    let mut rgba = vec![0; WIDTH * height * PIXEL_BYTES];
    assert!(canvas.read_pixels(&info, &mut rgba, WIDTH * PIXEL_BYTES, (0, 0)));
    rgba
}

fn changed_in_half(before: &[u8], after: &[u8], rect: Rect, side: MenuToggleSide) -> bool {
    let (left, right) = match side {
        MenuToggleSide::Left => (rect.left, rect.center_x()),
        MenuToggleSide::Right => (rect.center_x(), rect.right),
    };
    changed_in_rect(before, after, Rect::new(left, rect.top, right, rect.bottom))
}

fn changed_in_rect(before: &[u8], after: &[u8], rect: Rect) -> bool {
    (rect.top.floor() as usize..rect.bottom.ceil() as usize).any(|y| {
        let start = (y * WIDTH + rect.left.floor() as usize) * PIXEL_BYTES;
        let end = (y * WIDTH + rect.right.ceil() as usize) * PIXEL_BYTES;
        before[start..end] != after[start..end]
    })
}

#[test]
fn grid_keyboard_focus_marks_only_the_enabled_target_and_follows_arrow_keys() {
    let fonts = FontContext::new(FontMgr::new());
    for appearance in [theme::Appearance::Dark, theme::Appearance::Light] {
        let queue = PopupCommandQueue::new();
        let mut menu = grid_menu(&queue, &[false, true, true, true, true, true], 3);
        let PopupMenuEntry::ButtonGrid { columns, buttons } = &menu.request.entries[0] else {
            panic!("the fixture starts with a grid");
        };
        let rects = action_grid_button_rects(menu.item_rect(0, WIDTH as f32), *columns, buttons);
        let baseline = pixels(&mut menu, &fonts, appearance);
        for (named, target) in [
            (NamedKey::Home, 1),
            (NamedKey::ArrowRight, 2),
            (NamedKey::ArrowDown, 5),
        ] {
            menu.handle_keyboard_input(&key(named));
            let focused = pixels(&mut menu, &fonts, appearance);
            for (index, &rect) in rects.iter().enumerate() {
                assert_eq!(changed_in_rect(&baseline, &focused, rect), index == target);
            }
            assert_eq!(menu.request.handle.take_selected_action(), None);
            assert!(queue.drain().is_empty());
        }
    }
}

#[test]
fn keyboard_opening_paints_initial_selection_without_waiting_for_an_arrow_key() {
    let fonts = FontContext::new(FontMgr::new());
    for appearance in [theme::Appearance::Dark, theme::Appearance::Light] {
        let queue = PopupCommandQueue::new();
        let mut pointer = toggle_menu(&queue, false);
        pointer.request.entries = vec![PopupMenuEntry::action(10, "fixture.child")];
        pointer.request.is_submenu = true;
        let baseline = pixels(&mut pointer, &fonts, appearance);
        pointer.request.initial_selection =
            crate::widgets::PopupMenuInitialSelection::FirstSelectable;
        let mut keyboard =
            MenuPopup::new(pointer.request, None, pointer.appearance, pointer.producer);
        assert_ne!(baseline, pixels(&mut keyboard, &fonts, appearance));
        assert_eq!(keyboard.request.handle.take_selected_action(), None);
        assert!(queue.drain().is_empty());
    }
}

#[test]
fn keyboard_focus_marks_its_half_even_when_that_value_is_already_selected() {
    let fonts = FontContext::new(FontMgr::new());
    for appearance in [theme::Appearance::Dark, theme::Appearance::Light] {
        for selected_right in [false, true] {
            let queue = PopupCommandQueue::new();
            let mut menu = toggle_menu(&queue, selected_right);
            let original = menu.request.entries.clone();
            let unfocused = pixels(&mut menu, &fonts, appearance);
            let rect = menu_toggle_rect(menu.item_rect(0, WIDTH as f32));
            menu.handle_keyboard_input(&key(NamedKey::Home));
            let initial = pixels(&mut menu, &fonts, appearance);
            assert_ne!(
                initial, unfocused,
                "entering the toggle row must show keyboard focus"
            );
            for (named, focused, untouched) in [
                (
                    NamedKey::ArrowLeft,
                    MenuToggleSide::Left,
                    MenuToggleSide::Right,
                ),
                (
                    NamedKey::ArrowRight,
                    MenuToggleSide::Right,
                    MenuToggleSide::Left,
                ),
            ] {
                menu.handle_keyboard_input(&key(named));
                let preview = pixels(&mut menu, &fonts, appearance);
                assert!(changed_in_half(&unfocused, &preview, rect, focused));
                assert!(!changed_in_half(&unfocused, &preview, rect, untouched));
                assert!(menu.request.entries == original);
                assert_eq!(menu.request.handle.take_selected_action(), None);
                assert!(queue.drain().is_empty());
            }
        }
    }
}
