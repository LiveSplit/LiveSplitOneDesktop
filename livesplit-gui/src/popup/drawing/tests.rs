//! CPU-raster checks of the current backend's popup chrome painting.
//!
//! These tests own small, freshly cleared surfaces and inspect actual production
//! painting, without fonts, native windows, clipboard, compositor or GPU. Keep each
//! surface alive through its borrowed pixel inspection. Native shadows and alpha
//! capabilities remain outside this module's coverage; no global style is changed.

use crate::{
    appearance::theme::{Contrast, ContrastColors},
    graphics::{Pixmap, Surface, surfaces},
    platform::window::popup::POPUP_CHROME,
    popup::drawing::{
        material::{self, Backdrop},
        *,
    },
};
use std::io;

// All dimensions are logical pixels at the raster's unit scale. Padding keeps
// the outside sample clear; a radius-eight corner is well outside the curve at
// (4,4), while (14,4) is on the straight top edge, away from curve antialiasing.
const SURFACE_SIDE: i32 = 32;
const PANEL_ORIGIN: f32 = 4.0;
const PANEL_SIDE: f32 = 20.0;
const ROUNDED_RADIUS: f32 = 8.0;
const BORDER_WIDTH: f32 = 2.0;
const CENTER: (i32, i32) = (14, 14);
const CORNER: (i32, i32) = (4, 4);
const OUTSIDE: (i32, i32) = (0, 0);
const TOP_EDGE: (i32, i32) = (14, 4);

fn panel() -> Rect {
    Rect::from_xywh(PANEL_ORIGIN, PANEL_ORIGIN, PANEL_SIDE, PANEL_SIDE)
}

fn render(draw: impl FnOnce(&Canvas)) -> io::Result<Surface> {
    let mut surface = surfaces::raster_n32_premul((SURFACE_SIDE, SURFACE_SIDE))
        .ok_or_else(|| io::Error::other("popup chrome fixture raster allocation failed"))?;
    surface.canvas().clear(Color::TRANSPARENT);
    draw(surface.canvas());
    Ok(surface)
}

fn pixels(surface: &mut Surface) -> io::Result<Pixmap<'_>> {
    surface
        .peek_pixels()
        .ok_or_else(|| io::Error::other("popup chrome fixture has no readable raster pixels"))
}

fn assert_empty(pixels: &Pixmap<'_>) {
    // Check every logical pixel without assuming a native N32 channel order or
    // that any allocator-owned row padding was cleared by the canvas.
    for y in 0..SURFACE_SIDE {
        for x in 0..SURFACE_SIDE {
            assert_eq!(pixels.get_color((x, y)), Color::TRANSPARENT, "({x}, {y})");
        }
    }
}

#[test]
fn panel_fill_preserves_backend_corner_shape() -> io::Result<()> {
    for (radius, corner_color) in [
        (0.0, Color::WHITE),
        (
            ROUNDED_RADIUS,
            if cfg!(target_os = "windows") {
                Color::WHITE
            } else {
                Color::TRANSPARENT
            },
        ),
    ] {
        let mut surface = render(|canvas| {
            let mut paint = Paint::default();
            paint.set_anti_alias(true);
            paint.set_color(Color::WHITE);
            draw_popup_panel_fill(
                canvas,
                panel(),
                POPUP_CHROME.radius(radius),
                &paint,
                Backdrop::Opaque,
            );
        })?;
        let pixels = pixels(&mut surface)?;
        assert_eq!(pixels.get_color(CENTER), Color::WHITE, "radius {radius}");
        assert_eq!(pixels.get_color(OUTSIDE), Color::TRANSPARENT);
        assert_eq!(pixels.get_color(CORNER), corner_color, "radius {radius}");
    }

    Ok(())
}

#[test]
fn border_paint_preserves_backend_and_width_policy() -> io::Result<()> {
    for (width, painted) in [
        (BORDER_WIDTH, !cfg!(target_os = "windows")),
        (0.0, false),
        (-BORDER_WIDTH, false),
    ] {
        let mut surface = render(|canvas| {
            draw_popup_border(
                canvas,
                panel(),
                ROUNDED_RADIUS,
                width,
                Color::WHITE,
                POPUP_CHROME.border,
                Backdrop::Opaque,
            );
        })?;
        let pixels = pixels(&mut surface)?;

        if painted {
            assert_eq!(pixels.get_color(TOP_EDGE), Color::WHITE);
            assert_eq!(pixels.get_color(CENTER), Color::TRANSPARENT);
            assert_eq!(pixels.get_color(OUTSIDE), Color::TRANSPARENT);
        } else {
            assert_empty(&pixels);
        }
    }

    Ok(())
}

#[test]
fn shadow_paint_preserves_interactive_and_passive_policy() -> io::Result<()> {
    // Without a material; the last test covers popups with one.
    for (focusable, painted) in [(true, !cfg!(target_os = "windows")), (false, true)] {
        let mut surface = render(|canvas| {
            draw_popup_shadow(
                canvas,
                panel(),
                ROUNDED_RADIUS,
                Color::WHITE,
                POPUP_CHROME.shadow(focusable),
                false,
            );
        })?;
        let pixels = pixels(&mut surface)?;

        if painted {
            assert_eq!(pixels.get_color(CENTER), Color::WHITE);
            assert_eq!(pixels.get_color(OUTSIDE), Color::TRANSPARENT);
        } else {
            assert_empty(&pixels);
        }
    }

    Ok(())
}

#[test]
fn a_clipped_border_keeps_its_full_width_inside_the_panel() -> io::Result<()> {
    if !POPUP_CHROME.border {
        return Ok(());
    }

    let mut surface = render(|canvas| {
        let _panel = clip_to_popup_panel(canvas, panel(), ROUNDED_RADIUS);
        draw_popup_border(
            canvas,
            panel(),
            ROUNDED_RADIUS,
            BORDER_WIDTH,
            Color::WHITE,
            POPUP_CHROME.border,
            Backdrop::Opaque,
        );
    })?;
    let pixels = pixels(&mut surface)?;

    // Both rows of the two-pixel border, on the straight top edge.
    let (x, y) = TOP_EDGE;
    assert_eq!(pixels.get_color((x, y)), Color::WHITE);
    assert_eq!(pixels.get_color((x, y + 1)), Color::WHITE);
    assert_eq!(pixels.get_color((x, y - 1)), Color::TRANSPARENT);
    assert_eq!(pixels.get_color((x, y + 2)), Color::TRANSPARENT);

    Ok(())
}

#[test]
fn painted_menu_highlights_use_the_matching_ink_on_glass_and_opaque_panels() -> io::Result<()> {
    for base in [Appearance::Dark, Appearance::Light] {
        for appearance in [base, base.with_contrast(Contrast::Increased)] {
            for material in [false, true] {
                let backdrop = Backdrop::for_appearance(appearance, material);
                for highlight in [RowHighlight::Hover, RowHighlight::Selection] {
                    let (fill, ink) =
                        if highlight == RowHighlight::Selection || appearance.has_high_contrast() {
                            (
                                appearance.selected_row_top_color(),
                                appearance.selected_text_color(),
                            )
                        } else {
                            (
                                backdrop.hover_row(appearance.hover_row_color()),
                                appearance.text_color(),
                            )
                        };
                    let mut surface = render(|canvas| {
                        assert_eq!(
                            draw_menu_highlight(canvas, panel(), appearance, backdrop, highlight),
                            ink
                        );
                    })?;
                    assert_eq!(pixels(&mut surface)?.get_color(CENTER), fill);
                }
            }
        }
    }
    Ok(())
}

#[test]
fn disabled_menu_entries_use_the_disabled_role_in_every_contrast() {
    let forced = ContrastColors {
        canvas: Color::from_rgb(12, 13, 14),
        text: Color::from_rgb(241, 242, 243),
        button: Color::from_rgb(24, 25, 26),
        button_text: Color::from_rgb(221, 222, 223),
        highlight: Color::from_rgb(250, 240, 20),
        highlight_text: Color::from_rgb(10, 20, 30),
        disabled_text: Color::from_rgb(180, 181, 182),
        link: Color::from_rgb(30, 220, 240),
    };
    for base in [Appearance::Dark, Appearance::Light] {
        for contrast in [
            Contrast::Standard,
            Contrast::Increased,
            Contrast::Forced(forced),
        ] {
            let appearance = base.with_contrast(contrast);
            for emphasized in [false, true] {
                assert_eq!(
                    menu_entry_text_color(appearance, Backdrop::Opaque, false, emphasized),
                    appearance.disabled_text_color()
                );
            }
            assert_eq!(
                menu_entry_text_color(appearance, Backdrop::Opaque, true, false),
                appearance.text_color()
            );
            assert_eq!(
                menu_entry_text_color(appearance, Backdrop::Opaque, true, true),
                appearance.selected_text_color()
            );

            // Over glass only disabled entries change, to the material's role.
            let glass = Backdrop::Glass(material::theme_of(appearance.panel_fill_color()));
            assert_eq!(
                menu_entry_text_color(appearance, glass, false, false),
                glass.disabled_text(appearance.disabled_text_color())
            );
            assert_eq!(
                menu_entry_text_color(appearance, glass, true, false),
                appearance.text_color()
            );
        }
    }
}

#[test]
fn a_native_material_replaces_the_panel_except_in_high_contrast() -> io::Result<()> {
    // A backend's system material replaces the whole panel in standard
    // contrast, so the retained shadow, fill and border must all stay off it.
    // High contrast keeps its opaque, matched panel over the material, and
    // without a material popups keep exactly the ordinary panel chrome.
    let forced = ContrastColors {
        canvas: Color::from_rgb(12, 13, 14),
        text: Color::from_rgb(241, 242, 243),
        button: Color::from_rgb(24, 25, 26),
        button_text: Color::from_rgb(221, 222, 223),
        highlight: Color::from_rgb(250, 240, 20),
        highlight_text: Color::from_rgb(10, 20, 30),
        disabled_text: Color::from_rgb(180, 181, 182),
        link: Color::from_rgb(30, 220, 240),
    };
    for base in [Appearance::Dark, Appearance::Light] {
        for contrast in [
            Contrast::Standard,
            Contrast::Increased,
            Contrast::Forced(forced),
        ] {
            for material in [false, true] {
                let appearance = base.with_contrast(contrast);
                let backdrop = Backdrop::for_appearance(appearance, material);
                let mut surface = render(|canvas| {
                    let mut paint = Paint::default();
                    paint.set_color(Color::WHITE);
                    draw_popup_panel_fill(canvas, panel(), ROUNDED_RADIUS, &paint, backdrop);
                    draw_popup_border(
                        canvas,
                        panel(),
                        ROUNDED_RADIUS,
                        BORDER_WIDTH,
                        Color::WHITE,
                        POPUP_CHROME.border,
                        backdrop,
                    );
                })?;
                let pixels = pixels(&mut surface)?;

                if material && contrast == Contrast::Standard {
                    assert_empty(&pixels);
                } else {
                    assert_eq!(pixels.get_color(CENTER), Color::WHITE, "{appearance:?}");
                }
            }
        }
    }

    // The window's shadow follows the material's shape, so the retained one
    // stays off in every contrast.
    for material in [false, true] {
        let mut surface = render(|canvas| {
            draw_popup_shadow(
                canvas,
                panel(),
                ROUNDED_RADIUS,
                Color::WHITE,
                POPUP_CHROME.shadow(false),
                material,
            );
        })?;
        let pixels = pixels(&mut surface)?;
        if material {
            assert_empty(&pixels);
        } else {
            assert_eq!(pixels.get_color(CENTER), Color::WHITE);
        }
    }

    Ok(())
}
