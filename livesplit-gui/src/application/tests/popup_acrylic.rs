//! Desktop pixel check for a software menu over its owner on Windows.
//! The caller supplies a painted menu with acrylic installed and keeps both
//! windows visible for the two samples. The test changes only its own pixels.

use crate::{
    Window,
    application::window_state::WindowState,
    graphics::{Color, Paint, Rect},
};
use std::{
    ptr,
    time::{Duration, Instant},
};
use windows_sys::Win32::Graphics::{
    Dwm::DwmFlush,
    Gdi::{GetDC, GetPixel, ReleaseDC},
};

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
            let pixels = composed_pixels(columns, y);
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

/// Read the composed menu at the two samples, after a compositor refresh.
#[track_caller]
fn composed_pixels(columns: [i32; 2], y: i32) -> [u32; 2] {
    // SAFETY: GetDC(NULL) lends the composed desktop DC on this thread.
    // Read only the two fixture pixels and release the DC before validating
    // the samples.
    let pixels = unsafe {
        assert!(DwmFlush() >= 0);
        let dc = GetDC(ptr::null_mut());
        assert!(!dc.is_null());
        let pixels = columns.map(|x| GetPixel(dc, x, y));
        ReleaseDC(ptr::null_mut(), dc);
        pixels
    };
    assert!(
        !pixels.contains(&u32::MAX),
        "GetPixel could not read the test menu"
    );
    pixels
}
