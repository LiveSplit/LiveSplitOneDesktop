//! Desktop pixel checks for native menus on Windows. The caller keeps the
//! menu above its test owner. These checks paint the owner and sample the
//! composed menu without changing Windows theme preferences.

use crate::{
    Window,
    application::{PopupState, window_state::WindowState},
    graphics::{Color, Paint, Rect},
    theme::Appearance,
};
use std::{
    array, ptr,
    time::{Duration, Instant},
};
use windows_sys::Win32::Graphics::{
    Dwm::DwmFlush,
    Gdi::{GetDC, GetPixel, ReleaseDC},
};

/// Compare a live menu, including a retint of the same HWND, with Explorer's
/// context menu sampled over the same solid backgrounds on a Windows 11 SDR
/// desktop. Black and white distinguish luminosity from a flat panel; the
/// saturated backgrounds distinguish a neutral tint from the right hue.
#[track_caller]
pub(crate) fn assert_menu_tints(owner: &mut WindowState, popup: &mut PopupState) {
    assert!(
        popup.popup.has_material(),
        "the fixture requires Windows transparency effects"
    );
    let window = &popup.window_state.window;
    let origin = window.surface_screen_position();
    let size = window.surface_size();
    // The right quarter of the fixture menu is blank, away from its label,
    // rounded corners and shadow. Compare channel medians over a small patch
    // as for the Explorer reference so an individual grain pixel cannot skew it.
    let x = origin.x + (3 * size.width / 4) as i32;
    let y = origin.y + (size.height / 2) as i32;
    let offsets = [-6, 0, 6];
    let points: [_; 9] = array::from_fn(|i| (x + offsets[i % 3], y + offsets[i / 3]));
    // DWM adds fine noise and the software surface retains one alpha unit
    // for hit testing. Allow for the grain and 8-bit composition rounding.
    const CHANNEL_TOLERANCE: u8 = 5;
    let mut samples = [
        (Color::BLACK, [43, 43, 43], [214, 214, 214]),
        (Color::from_rgb(26, 26, 26), [43, 43, 43], [218, 218, 218]),
        (
            Color::from_rgb(128, 128, 128),
            [47, 47, 47],
            [233, 233, 233],
        ),
        (Color::WHITE, [52, 52, 52], [252, 252, 252]),
        (Color::RED, [135, 7, 7], [255, 213, 213]),
        (Color::GREEN, [7, 77, 7], [210, 255, 210]),
        (Color::BLUE, [21, 21, 223], [214, 214, 255]),
        (
            Color::from_rgb(110, 45, 155),
            [74, 18, 112],
            [232, 220, 240],
        ),
    ];

    for appearance in [Appearance::Dark, Appearance::Light] {
        popup.popup.sync_window_theme(window, appearance);
        for (background, dark, light) in samples {
            owner
                .presenter
                .render_ready(|canvas| {
                    canvas.clear(background);
                    Ok(())
                })
                .unwrap();
            let expected = if appearance == Appearance::Dark {
                dark
            } else {
                light
            };
            let deadline = Instant::now() + Duration::from_secs(1);
            loop {
                let pixels = composed_pixels(points).map(u32::to_le_bytes);
                let rgb: [_; 3] = array::from_fn(|channel| {
                    let mut values = pixels.map(|p| p[channel]);
                    values.sort_unstable();
                    values[values.len() / 2]
                });
                if rgb
                    .into_iter()
                    .zip(expected)
                    .all(|(a, b)| a.abs_diff(b) <= CHANNEL_TOLERANCE)
                {
                    eprintln!("{appearance:?} over {background:?}: {rgb:?}, Explorer {expected:?}");
                    break;
                }
                assert!(
                    Instant::now() < deadline,
                    "{appearance:?} menu over {background:?}: expected RGB {expected:?}, got {rgb:?}"
                );
            }
        }
        // Retint over the same last background before changing its pixels.
        // This lets the first light sample observe just the theme change.
        samples.reverse();
    }
}

#[track_caller]
pub(crate) fn assert_blurs_owner(owner: &mut WindowState, popup: &Window) {
    // Sample the blank top padding inside the menu. Two points one stripe
    // apart have different colors on the unblurred owner. Both must pick up
    // the colored stripes through acrylic, and follow a change of hue without
    // repainting the popup. A flat panel and plain alpha both fail this test.
    const STRIPE_WIDTH_PX: usize = 4;
    let origin = popup.surface_screen_position();
    let x = origin.x + (24.0 * popup.scale_factor()) as i32;
    let y = origin.y + (5.0 * popup.scale_factor()) as i32;
    let owner_size = owner.window.surface_size();
    let owner_origin = owner.window.surface_screen_position();
    let columns = [x, x + STRIPE_WIDTH_PX as i32];
    assert!(
        columns
            .iter()
            .all(|&x| (0..owner_size.width as i32).contains(&(x - owner_origin.x)))
    );
    assert!((0..owner_size.height as i32).contains(&(y - owner_origin.y)));

    for color in [Color::RED, Color::BLUE] {
        owner
            .presenter
            .render(|canvas| {
                canvas.clear(Color::BLACK);
                let mut paint = Paint::default();
                paint.set_color(color);
                for left in (0..owner_size.width as usize).step_by(2 * STRIPE_WIDTH_PX) {
                    canvas.draw_rect(
                        Rect::from_xywh(
                            left as f32,
                            0.0,
                            STRIPE_WIDTH_PX as f32,
                            owner_size.height as f32,
                        ),
                        &paint,
                    );
                }
                Ok(())
            })
            .unwrap();

        // DWM can present the owner's GDI update before its acrylic effect
        // resamples that update. Allow the effect time to catch up across
        // refreshes. No popup redraw should be needed.
        let deadline = Instant::now() + Duration::from_secs(1);
        loop {
            let pixels = composed_pixels(columns.map(|x| (x, y)));
            if pixels.iter().all(|pixel| {
                let [red, _, blue, _] = pixel.to_le_bytes();
                red.cmp(&blue) == color.r().cmp(&color.b())
            }) {
                eprintln!("software acrylic over {color:?}: {pixels:x?}");
                break;
            }
            assert!(
                Instant::now() < deadline,
                "software menu did not blur the {color:?} stripes: {pixels:x?}"
            );
        }
    }
}

/// Read the composed menu at the supplied screen pixels after a compositor refresh.
#[track_caller]
fn composed_pixels<const N: usize>(points: [(i32, i32); N]) -> [u32; N] {
    // SAFETY: GetDC(NULL) lends the composed desktop DC on this thread.
    // Read only the fixture pixels and release the DC before validating
    // the samples.
    let pixels = unsafe {
        assert!(DwmFlush() >= 0);
        let dc = GetDC(ptr::null_mut());
        assert!(!dc.is_null());
        let pixels = points.map(|(x, y)| GetPixel(dc, x, y));
        ReleaseDC(ptr::null_mut(), dc);
        pixels
    };
    assert!(
        !pixels.contains(&u32::MAX),
        "GetPixel could not read the test menu"
    );
    pixels
}
