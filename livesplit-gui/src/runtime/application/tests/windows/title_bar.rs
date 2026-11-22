//! Windows desktop checks for repainting active and inactive captions. The
//! test switches only its own windows' requested theme and samples their
//! composed title bars, away from the title, caption buttons and borders.

use crate::{
    WindowDefinition, WindowLevel, WindowTheme,
    platform::{
        os::windows::present::WindowBitmap,
        windowing::{EventLoopOps, NativeWindowOps, SurfaceRequirements, WindowSpec},
    },
    runtime::application::tests::windows::{
        HELPER_WINDOW, NativeWindow, window_hwnd, with_event_loop,
    },
};
use dpi::{PhysicalPosition, PhysicalSize};
use std::{
    mem, thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::POINT,
    UI::WindowsAndMessaging::{
        DispatchMessageW, GA_ROOT, GetAncestor, GetForegroundWindow, GetSystemMetrics, MSG,
        PM_REMOVE, PeekMessageW, SM_CXSCREEN, SM_CYSCREEN, WindowFromPoint,
    },
};

// Allow the native activation and visibility animations to settle while still
// dispatching messages to the fixtures.
const COMPOSITOR_SETTLE_TIME: Duration = Duration::from_millis(650);
const MESSAGE_PUMP_INTERVAL: Duration = Duration::from_millis(10);

#[track_caller]
fn captions(windows: &[NativeWindow; 2]) -> [u32; 2] {
    let deadline = Instant::now() + COMPOSITOR_SETTLE_TIME;
    while Instant::now() < deadline {
        for window in windows {
            let hwnd = window_hwnd(window).unwrap();

            // SAFETY: PeekMessageW initializes the plain MSG before dispatch.
            // Only pump these fixtures while the harness owns the UI thread.
            unsafe {
                let mut message: MSG = mem::zeroed();
                while PeekMessageW(&mut message, hwnd, 0, 0, PM_REMOVE) != 0 {
                    DispatchMessageW(&message);
                }
            }
        }

        thread::sleep(MESSAGE_PUMP_INTERVAL);
    }

    // SAFETY: Querying the foreground HWND borrows no native resources.
    assert_eq!(
        unsafe { GetForegroundWindow() },
        window_hwnd(&windows[1]).unwrap()
    );
    let mut patch = WindowBitmap::new(1, 1).unwrap();
    windows.each_ref().map(|window| {
        let origin = window.outer_position().unwrap();
        let point = POINT {
            x: origin.x + window.outer_size().width as i32 / 3,
            y: origin.y + window.surface_position().y / 2,
        };
        // SAFETY: A lookup at a screen point only borrows the returned HWND.
        let hit = unsafe { GetAncestor(WindowFromPoint(point), GA_ROOT) };
        assert_eq!(
            hit,
            window_hwnd(window).unwrap(),
            "caption sample is obscured"
        );
        patch.capture_desktop(point.x, point.y)[0]
    })
}

fn rgb_distance(first: u32, second: u32) -> u32 {
    first.to_le_bytes()[..3]
        .iter()
        .zip(second.to_le_bytes())
        .map(|(&a, b)| u32::from(a.abs_diff(b)))
        .sum()
}

#[test]
#[ignore = "shows two windows and samples their title bars on the Windows desktop"]
fn live_caption_colors_match_windows_opened_in_each_theme() {
    with_event_loop(|event_loop| {
        // Keep both title bars in the central part of the primary display.
        // SAFETY: These metrics have no arguments beyond the requested index.
        let (center_x, center_y) = unsafe {
            (
                GetSystemMetrics(SM_CXSCREEN) / 2,
                GetSystemMetrics(SM_CYSCREEN) / 2,
            )
        };
        let show = |theme| {
            let definition = WindowDefinition::new(HELPER_WINDOW, "")
                .surface_size(PhysicalSize::new(320, 96))
                .theme(Some(theme));
            let windows = [true, false].map(|left| {
                let window = event_loop
                    .create_window(&WindowSpec {
                        definition: &definition,
                        owner: None,
                        transparent: false,
                        surface: SurfaceRequirements::default(),
                    })
                    .unwrap();
                let width = window.outer_size().width as i32;
                let x = if left { center_x - width } else { center_x };
                window.set_outer_position(PhysicalPosition::new(x, center_y));
                window.set_visible(true);
                window
            });
            windows[1].focus_window();
            // Raise both after acquiring the foreground. Windows can keep
            // an initially inactive fixture behind the launching application.
            for window in &windows {
                window.set_window_level(WindowLevel::AlwaysOnTop);
            }
            windows
        };
        let reference = |theme| captions(&show(theme));
        let dark = reference(WindowTheme::Dark);
        let light = reference(WindowTheme::Light);
        let windows = show(WindowTheme::Dark);
        // Finish showing both windows in the opening theme before switching.
        captions(&windows);

        for (theme, expected) in [(WindowTheme::Light, light), (WindowTheme::Dark, dark)] {
            for window in &windows {
                window.set_theme(Some(theme));
            }

            let actual = captions(&windows);
            for index in 0..actual.len() {
                // The compositor can tint a fresh caption with the wallpaper
                // or use its solid inactive fallback. Allow that small variation
                // relative to the dark/light separation on this desktop.
                let separation = rgb_distance(light[index], dark[index]);
                assert!(
                    separation > 0,
                    "the test requires distinct title-bar palettes"
                );
                assert!(
                    rgb_distance(actual[index], expected[index]) <= separation / 8,
                    "{theme:?} caption {index}: got {:#08x}, expected near {:#08x}",
                    actual[index],
                    expected[index]
                );
            }
        }
    });
}
