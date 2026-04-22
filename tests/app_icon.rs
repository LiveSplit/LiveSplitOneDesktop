//! Check the build-generated raster consumed by the desktop packaging and UI.

use image::ImageFormat;

#[test]
fn icon_keeps_transparency_and_all_three_lights() {
    let png = include_bytes!(concat!(env!("OUT_DIR"), "/app-icon.png"));
    let icon = image::load_from_memory_with_format(png, ImageFormat::Png)
        .unwrap()
        .into_rgba8();
    let side = icon.width();
    assert_eq!(side, icon.height());
    assert_eq!(icon.get_pixel(0, 0)[3], 0);

    // Probe well inside the three lights, away from antialiasing and shadows.
    // Each must remain opaque and retain its dominant channel at every size.
    for (x, y, channel) in [(50, 32, 0), (71, 68, 1), (29, 68, 2)] {
        let rgba = icon.get_pixel(side * x / 100, side * y / 100);
        assert_eq!(rgba[3], 255);
        assert!(rgba[channel] > rgba[(channel + 1) % 3]);
        assert!(rgba[channel] > rgba[(channel + 2) % 3]);
    }
}
