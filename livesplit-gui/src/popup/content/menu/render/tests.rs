//! CPU evidence that menu keyboard targets are visible before any further input.
//!
//! The fixture supplies text and fonts, opens no window and pins no font pixels.
//! Painting focus may change only the targeted control in either appearance.

use crate::{
    PopupCommandQueue,
    graphics::{AlphaType, ColorType, ImageInfo, icons::PLUS_ICON, surfaces, text::FontMgr},
    host::window::anchor::PopupAnchor,
    interaction::events::NamedKey,
    popup::{
        content::menu::{
            MENU_PADDING,
            render::*,
            tests::{grid_menu, key, menu_request, open_menu, toggle_menu},
        },
        drawing::{MENU_PANEL_RADIUS, material::Backdrop},
    },
    widgets::{
        ButtonProps, ButtonVisualState, IconDefinition, IconStyle, PopupMenuEntry,
        PopupMenuInitialSelection, PopupMenuPopupRequest, Widget, draw_button,
    },
};

/// Independent reference painting of one icon, compiled from its definition
/// for each call, to compare retained presentations against.
#[track_caller]
fn draw_icon_in_rect(
    canvas: &Canvas,
    fonts: &FontContext,
    icon_rect: Rect,
    definition: &'static IconDefinition,
    color: Color,
    size: f32,
    stroke_width: f32,
) -> GuiResult<()> {
    let mut icon = Icon::from_definition(definition)
        .expect("popup menu icon definition should be valid")
        .with_style(IconStyle {
            size,
            color,
            stroke_width,
            absolute_stroke_width: true,
            ..IconStyle::default()
        });
    <Icon as Widget<()>>::layout(&mut icon, fonts, icon_rect)?;
    <Icon as Widget<()>>::draw(&mut icon, canvas, fonts, false)
}

// Logical width matching the menu fixture. Readback uses packed RGBA bytes.
const WIDTH: usize = 240;
const PIXEL_BYTES: usize = 4;

#[track_caller]
fn pixels(menu: &mut MenuPopup, fonts: &FontContext, appearance: theme::Appearance) -> Vec<u8> {
    let height = menu.popup_height().ceil() as usize;
    let mut surface = surfaces::raster_n32_premul((WIDTH as i32, height as i32)).unwrap();
    let canvas = surface.canvas();
    menu.render(
        canvas,
        fonts,
        WIDTH as f32,
        height as f32,
        PopupSurface {
            chrome: crate::platform::window::popup::POPUP_CHROME,
            appearance,
            material: false,
        },
    )
    .unwrap();

    let info = ImageInfo::new(
        (WIDTH as i32, height as i32),
        ColorType::RGBA8888,
        AlphaType::Premul,
    );

    let mut rgba = vec![0; WIDTH * height * PIXEL_BYTES];
    assert!(canvas.read_pixels(&info, &mut rgba, WIDTH * PIXEL_BYTES, (0, 0)));
    rgba
}

#[test]
fn toggle_halves_use_the_shared_inside_outline_without_crossing_the_seam() {
    let fonts = FontContext::new(FontMgr::new());
    // Leave visible space outside the toggle so an outward stroke cannot pass
    // merely because the surface clip hid it. Labels do not affect the oracle.
    let item = Rect::from_xywh(8.0, 8.0, 224.0, 40.0);
    let rect = menu_control_rect(item);
    const HEIGHT: usize = 64;

    for appearance in [theme::Appearance::Dark, theme::Appearance::Light] {
        for side in [MenuToggleSide::Left, MenuToggleSide::Right] {
            for selected in [MenuToggleSide::Left, MenuToggleSide::Right] {
                let style = appearance.segmented_control_style();
                let focused = match side {
                    MenuToggleSide::Left => {
                        Rect::new(rect.left, rect.top, rect.center_x(), rect.bottom)
                    }
                    MenuToggleSide::Right => {
                        Rect::new(rect.center_x(), rect.top, rect.right, rect.bottom)
                    }
                };

                let render = |highlight, reference| {
                    let mut surface =
                        surfaces::raster_n32_premul((WIDTH as i32, HEIGHT as i32)).unwrap();
                    let canvas = surface.canvas();
                    canvas.clear(Color::TRANSPARENT);
                    draw_menu_toggle(
                        canvas,
                        &fonts,
                        item,
                        ["fixture.left", "fixture.right"],
                        selected,
                        highlight,
                        &style,
                    );

                    if reference {
                        draw_control_outline(
                            canvas,
                            focused,
                            style.border_radius,
                            style.focused_border_width,
                            style.colors.focused_border,
                        );
                    }

                    let mut pixels = vec![0; WIDTH * HEIGHT * PIXEL_BYTES];
                    assert!(canvas.read_pixels(
                        &ImageInfo::new(
                            (WIDTH as i32, HEIGHT as i32),
                            ColorType::RGBA8888,
                            AlphaType::Premul
                        ),
                        &mut pixels,
                        WIDTH * PIXEL_BYTES,
                        (0, 0)
                    ));
                    pixels
                };
                // Keyboard focus retains the applied-value fill, whereas hover
                // can change the other half's fill. Compare against idle paint.
                let idle = render(None, false);
                let actual = render(Some(ControlHighlight::Keyboard(side)), false);
                let expected = render(None, true);
                assert!(
                    actual == expected,
                    "the focused half uses the shared outline"
                );
                assert!(actual != idle, "keyboard focus remains visible");

                for y in 0..HEIGHT {
                    for x in 0..WIDTH {
                        if !focused.contains(Point::new(x as f32 + 0.5, y as f32 + 0.5)) {
                            let offset = (y * WIDTH + x) * PIXEL_BYTES;
                            assert_eq!(
                                &actual[offset..offset + PIXEL_BYTES],
                                &idle[offset..offset + PIXEL_BYTES]
                            );
                        }
                    }
                }
            }
        }
    }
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
        let PopupMenuEntry::ButtonGrid { columns, buttons } = &menu.rows.entries()[0] else {
            panic!("the fixture starts with a grid");
        };

        let rects: Vec<_> =
            action_grid_button_rects(menu.item_rect(0, WIDTH as f32), *columns, buttons).collect();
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

            assert!(queue.drain().is_empty());
        }
    }
}

#[test]
fn shared_grid_controls_preserve_cell_paint_and_cache_unchanged_presentations() {
    let fonts = FontContext::new(FontMgr::new());
    let bounds = Rect::from_wh(WIDTH as f32, 90.0);

    for appearance in [theme::Appearance::Dark, theme::Appearance::Light] {
        let queue = PopupCommandQueue::new();
        let buttons = [
            PopupMenuButton::action(0, &PLUS_ICON, "fixture.add", "fixture.add-help"),
            PopupMenuButton::disabled_action(
                1,
                &PLUS_ICON,
                "fixture.disabled",
                "fixture.disabled-help",
            )
            .with_icon_stroke_width(2.5),
        ];
        let entries = [PopupMenuEntry::button_grid(2, buttons)];
        let mut controls =
            grids::Controls::new(&entries, appearance, Backdrop::Opaque, &queue.producer());

        for highlight in [
            None,
            Some(ControlHighlight::Pointer(0)),
            Some(ControlHighlight::Keyboard(0)),
            Some(ControlHighlight::Keyboard(1)),
        ] {
            let mut actual = surfaces::raster_n32_premul((WIDTH as i32, 90)).unwrap();
            let mut reference = surfaces::raster_n32_premul((WIDTH as i32, 90)).unwrap();
            actual.canvas().clear(Color::TRANSPARENT);
            reference.canvas().clear(Color::TRANSPARENT);
            draw_menu_button_grid(
                actual.canvas(),
                &fonts,
                bounds,
                2,
                &buttons,
                highlight,
                &mut controls.rows[0],
            )
            .unwrap();

            // Independent former presentation: the full button cell, then an
            // icon laid into its inset bounds, with no separate text content.
            // Its colors are the ones the popup uses over an opaque panel.
            let mut style = appearance.button_style();
            style.colors = Backdrop::Opaque.buttons(style.colors);

            for (index, (button, rect)) in buttons
                .iter()
                .zip(action_grid_button_rects(bounds, 2, &buttons))
                .enumerate()
            {
                let hovered = button.enabled
                    && (highlight == Some(ControlHighlight::Pointer(index))
                        || highlight == Some(ControlHighlight::Keyboard(index)));

                draw_button(
                    reference.canvas(),
                    &fonts,
                    &style,
                    ButtonProps {
                        label: "",
                        rect,
                        state: ButtonVisualState {
                            hovered,
                            pressed: false,
                        },
                        enabled: button.enabled,
                        focused: button.enabled
                            && highlight == Some(ControlHighlight::Keyboard(index)),
                    },
                );

                draw_icon_in_rect(
                    reference.canvas(),
                    &fonts,
                    rect.with_inset((4.0, 4.0)),
                    button.icon,
                    if button.enabled {
                        style.colors.text
                    } else {
                        style.colors.disabled_text
                    },
                    8.0,
                    button.icon_stroke_width.unwrap_or(3.5),
                )
                .unwrap();
            }

            assert!(
                actual.peek_pixels().unwrap().bytes() == reference.peek_pixels().unwrap().bytes()
            );
        }

        let mut menu = grid_menu(&queue, &[true, false], 2);
        pixels(&mut menu, &fonts, appearance);
        let cached = menu.paint.grid_controls.as_ref().unwrap().rows[0].as_ptr();
        pixels(&mut menu, &fonts, appearance);

        assert_eq!(
            menu.paint.grid_controls.as_ref().unwrap().rows[0].as_ptr(),
            cached
        );
    }
}

#[test]
fn keyboard_opening_paints_initial_selection_without_waiting_for_an_arrow_key() {
    let fonts = FontContext::new(FontMgr::new());

    for appearance in [theme::Appearance::Dark, theme::Appearance::Light] {
        let queue = PopupCommandQueue::new();
        let request = |initial_selection| PopupMenuPopupRequest {
            anchor: PopupAnchor::Beside(Rect::from_wh(200.0, 30.0)),
            initial_selection,
            ..menu_request(vec![
                PopupMenuEntry::action(10, "fixture.child").with_dirty(true),
            ])
        };
        let mut pointer = open_menu(
            &queue,
            request(PopupMenuInitialSelection::None),
            theme::Appearance::Dark,
        );
        let baseline = pixels(&mut pointer, &fonts, appearance);
        let mut keyboard = open_menu(
            &queue,
            request(PopupMenuInitialSelection::FirstSelectable),
            theme::Appearance::Dark,
        );
        let highlighted = pixels(&mut keyboard, &fonts, appearance);
        assert_ne!(baseline, highlighted);

        // The dirty indicator uses the same ink as the label and icon. Its
        // center is solid on every text backend, independent of glyph hinting.
        let row = keyboard.item_rect(0, WIDTH as f32);
        let at = |x: usize| (row.center_y() as usize * WIDTH + x) * PIXEL_BYTES;
        let indicator = at(WIDTH - 20);
        let fill = at(WIDTH / 2);
        for (offset, color) in [
            (indicator, appearance.selected_text_color()),
            (fill, appearance.selected_row_top_color()),
        ] {
            assert_eq!(
                &highlighted[offset..offset + PIXEL_BYTES],
                &[color.r(), color.g(), color.b(), color.a()]
            );
        }
        assert!(queue.drain().is_empty());
    }
}

#[test]
fn keyboard_focus_marks_its_half_even_when_that_value_is_already_selected() {
    let fonts = FontContext::new(FontMgr::new());

    for appearance in [theme::Appearance::Dark, theme::Appearance::Light] {
        for selected in [MenuToggleSide::Left, MenuToggleSide::Right] {
            let queue = PopupCommandQueue::new();
            let mut menu = toggle_menu(&queue, selected);
            let original = menu.rows.entries().to_vec();
            let unfocused = pixels(&mut menu, &fonts, appearance);
            let rect = menu_control_rect(menu.item_rect(0, WIDTH as f32));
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
                assert!(menu.rows.entries() == original);
                assert!(queue.drain().is_empty());
            }
        }
    }
}

#[test]
fn edge_rows_and_the_retained_shadow_stay_inside_the_rounded_corners() {
    // Windows draws square popup panels; there is no corner to leak past.
    if crate::platform::window::popup::POPUP_CHROME.radius(MENU_PANEL_RADIUS) <= 0.0 {
        return;
    }

    // Logical pixels. Rows start below the menu's vertical padding and span
    // the full width, so their square ends reach into the rounded corners.
    const ROW_INSET: usize = 6;
    // Logical pixels from the side: inside the bottom corners' rounding, where
    // the downward-offset shadow would show as a dark wedge.
    const SHADOW_WEDGE_X: usize = 4;

    let fonts = FontContext::new(FontMgr::new());
    for appearance in [theme::Appearance::Dark, theme::Appearance::Light] {
        let queue = PopupCommandQueue::new();
        // One keyboard-selected row covers both the top and bottom edges.
        let mut menu = open_menu(
            &queue,
            PopupMenuPopupRequest {
                anchor: PopupAnchor::Beside(Rect::from_wh(200.0, 30.0)),
                initial_selection: PopupMenuInitialSelection::FirstSelectable,
                ..menu_request(vec![PopupMenuEntry::action(10, "fixture.only")])
            },
            theme::Appearance::Dark,
        );

        let height = menu.popup_height().ceil() as usize;
        let rgba = pixels(&mut menu, &fonts, appearance);
        for (x, y) in [
            (0, ROW_INSET),
            (WIDTH - 1, ROW_INSET),
            (0, height - 1 - ROW_INSET),
            (WIDTH - 1, height - 1 - ROW_INSET),
            (SHADOW_WEDGE_X, height - 1),
            (WIDTH - 1 - SHADOW_WEDGE_X, height - 1),
        ] {
            let alpha = rgba[(y * WIDTH + x) * PIXEL_BYTES + 3];
            assert_eq!(alpha, 0, "({x}, {y}) is outside the rounded panel");
        }
    }
}

#[test]
fn entry_icons_are_built_once_on_first_paint_and_repaint_identically() {
    let fonts = FontContext::new(FontMgr::new());
    let queue = PopupCommandQueue::new();
    let mut menu = open_menu(
        &queue,
        menu_request(vec![
            PopupMenuEntry::action(1, "fixture.icon").with_icon(&PLUS_ICON),
            PopupMenuEntry::header("fixture.header"),
            PopupMenuEntry::action(2, "fixture.plain"),
            PopupMenuEntry::disabled_action(3, "fixture.disabled").with_icon(&PLUS_ICON),
        ]),
        theme::Appearance::Dark,
    );
    assert!(menu.paint.entry_icons.is_none());

    for appearance in [theme::Appearance::Dark, theme::Appearance::Light] {
        let first = pixels(&mut menu, &fonts, appearance);
        let built = menu
            .paint
            .entry_icons
            .as_ref()
            .map(|icons| icons.iter().map(Option::is_some).collect::<Vec<_>>());
        assert_eq!(built, Some(vec![true, false, false, true]));

        // Retained icons are only recolored and placed: a repaint matches the
        // first paint pixel for pixel, also once they were painted in the
        // other appearance.
        assert!(pixels(&mut menu, &fonts, appearance) == first);
    }
}

#[test]
fn enlarged_menu_row_centers_the_icon_beside_its_label() {
    let fonts = FontContext::new(FontMgr::new());
    let queue = PopupCommandQueue::new();

    for factor in [1.0, 2.25] {
        let scale = theme::TextScale::new(factor).unwrap();
        let mut menu = open_menu(
            &queue,
            menu_request(vec![
                PopupMenuEntry::action(1, "fixture.icon").with_icon(&PLUS_ICON),
            ]),
            theme::Appearance::Dark.with_text_scale(scale),
        );
        let rgba = pixels(
            &mut menu,
            &fonts,
            theme::Appearance::Dark.with_text_scale(scale),
        );

        // The middle of the plus must intersect the row's centerline. Sample
        // a second pixel in the same gutter to avoid relying on theme colors.
        let row = menu.item_rect(0, WIDTH as f32).center_y() as usize;
        let pixel = |x: usize| {
            let start = (row * WIDTH + x) * PIXEL_BYTES;
            &rgba[start..start + PIXEL_BYTES]
        };
        let gutter = MENU_PADDING as usize..label_x(true) as usize;
        assert!(gutter.clone().any(|x| pixel(x) != pixel(gutter.start)));
    }
}
