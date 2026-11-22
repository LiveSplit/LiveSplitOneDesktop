//! Desktop pixel checks for native menus on Windows. The caller keeps the
//! menu above its test owner. These checks paint the owner and sample the
//! composed menu without changing Windows theme preferences.

use crate::{
    Window, WindowKey,
    appearance::theme::{Appearance, LiveAppearance},
    graphics::{Color, Paint, Rect},
    platform::windows::present::WindowBitmap,
    runtime::application::{Application, Runner, window_state::WindowState},
};
use std::{
    array, thread,
    time::{Duration, Instant},
};

/// Compare a live menu, including a retint of the same HWND, with Explorer's
/// context menu sampled over the same solid backgrounds on a Windows 11 SDR
/// desktop. Black and white distinguish luminosity from a flat panel; the
/// saturated backgrounds distinguish a neutral tint from the right hue.
#[track_caller]
pub(crate) fn assert_menu_tints(runner: &mut Runner<impl Application>, live: &mut LiveAppearance) {
    let popup = &runner.popups.entries()[0];
    assert!(
        popup.popup.has_material(),
        "the fixture requires Windows transparency effects"
    );
    let window = &popup.window_state.window;
    let id = popup.id();
    let origin = window.surface_screen_position();
    let size = window.surface_size();
    // The right quarter of the fixture menu is blank, away from its label,
    // rounded corners and shadow. Compare channel medians over a small patch
    // as for the Explorer reference so an individual grain pixel cannot skew it.
    let x = origin.x + (3 * size.width / 4) as i32;
    let y = origin.y + (size.height / 2) as i32;
    // Explorer's reference grid used a six-pixel spacing on each axis.
    const SPACING: usize = 6;
    const SIDE: usize = 2 * SPACING + 1;
    let offsets: [_; 9] = array::from_fn(|i| (i / 3 * SIDE + i % 3) * SPACING);
    let mut patch = WindowBitmap::new(SIDE, SIDE).unwrap();
    // Alternate neutral and colored backgrounds. Even where two grays
    // produce the same dark menu color, a stale frame must fail the check.
    let mut samples = [
        (Color::BLACK, [43, 43, 43], [214, 214, 214]),
        (Color::RED, [135, 7, 7], [255, 213, 213]),
        (Color::from_rgb(26, 26, 26), [43, 43, 43], [218, 218, 218]),
        (Color::GREEN, [7, 77, 7], [210, 255, 210]),
        (
            Color::from_rgb(128, 128, 128),
            [47, 47, 47],
            [233, 233, 233],
        ),
        (Color::BLUE, [21, 21, 223], [214, 214, 255]),
        (Color::WHITE, [52, 52, 52], [252, 252, 252]),
        (
            Color::from_rgb(110, 45, 155),
            [74, 18, 112],
            [232, 220, 240],
        ),
    ];

    // The compositor's grain affects bright highlights more than dark
    // grays. Use each theme's measured tolerance for both presenters.
    for (appearance, tolerance) in [(Appearance::Dark, 2), (Appearance::Light, 4)] {
        // A real theme change retints the HWND and repaints the menu. The
        // layered bitmap's hit-test pixels must follow that same repaint.
        live.set(appearance);
        runner.popups.entries()[0].window_state.request_redraw();
        let deadline = Instant::now() + Duration::from_secs(2);
        while runner.popups.entries()[0].window_state.redraw_pending.get() {
            runner.render_popup(id).unwrap();
            assert!(Instant::now() < deadline, "the menu did not repaint");
            thread::sleep(Duration::from_millis(1));
        }

        let owner = runner.windows.get_mut(&WindowKey::new(1)).unwrap();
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
            let mut previous = None;
            loop {
                let frame = patch.capture_desktop(x - SPACING as i32, y - SPACING as i32);
                let pixels = offsets.map(|index| frame[index].to_le_bytes());
                let rgb: [_; 3] = array::from_fn(|channel| {
                    let mut values = pixels.map(|bgra| bgra[2 - channel]);
                    values.sort_unstable();
                    values[values.len() / 2]
                });
                // The first compositor refresh can still be transitioning.
                // Compare a settled patch across two refreshes.
                if previous.replace(rgb) == Some(rgb)
                    && rgb
                        .into_iter()
                        .zip(expected)
                        .all(|(a, b)| a.abs_diff(b) <= tolerance)
                {
                    eprintln!("{appearance:?} over {background:?}: {rgb:?}, Explorer {expected:?}");
                    break;
                }
                if Instant::now() >= deadline {
                    // Read a corner of the owner outside the popup and
                    // its shadow, so an obscured or stale background is
                    // distinguishable from an incorrect tint.
                    let owner_origin = owner.window.surface_screen_position();
                    let owner_pixel = patch.capture_desktop(owner_origin.x, owner_origin.y)[0];
                    panic!(
                        "{appearance:?} menu over {background:?}: expected RGB {expected:?}, \
                         got {rgb:?} with owner pixel {owner_pixel:08x}"
                    );
                }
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
    let mut patch = WindowBitmap::new(STRIPE_WIDTH_PX + 1, 1).unwrap();
    assert!(
        columns
            .iter()
            .all(|&x| (0..owner_size.width as i32).contains(&(x - owner_origin.x)))
    );
    assert!((0..owner_size.height as i32).contains(&(y - owner_origin.y)));

    for color in [Color::RED, Color::BLUE] {
        owner
            .presenter
            .render_frame(|canvas, _age| {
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
            let row = patch.capture_desktop(x, y);
            let pixels = [row[0], row[STRIPE_WIDTH_PX]];
            if pixels.iter().all(|pixel| {
                let [blue, _, red, _] = pixel.to_le_bytes();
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
