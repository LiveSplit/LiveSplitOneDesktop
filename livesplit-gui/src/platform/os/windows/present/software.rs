//! Native Windows raster presentation. Opaque and alpha windows share the same
//! DIB owner. Surface options govern rasterization and how GDI presents the result.
//!
//! The facade chooses fallback; callers retain the UI-thread window and release
//! borrowed pixel memory before presentation, resize or native resource teardown.
use crate::{
    GuiResult, WindowTheme,
    graphics::{self, Canvas},
    platform::{
        backend::NativeWindow,
        os::windows::present::{
            self,
            bitmap::{WindowBitmap, present_layered_window},
            styles::SoftwareWindowStyle,
            workers::compositor_clock::CompositorClock,
        },
        windowing::NativeWindowOps,
    },
    presentation::contracts::SurfaceOptions,
};
use std::{io, rc::Rc};

pub(crate) struct Presenter {
    _style: SoftwareWindowStyle,
    bitmap: Option<WindowBitmap>,
    window: NativeWindow,
    options: SurfaceOptions,
    size: (u32, u32),
    clock: Option<Rc<CompositorClock>>,
    ticket: Option<u64>,
    previous_frame: bool,
}

impl Presenter {
    pub(crate) fn new(
        window: NativeWindow,
        options: SurfaceOptions,
        clock: Option<Rc<CompositorClock>>,
    ) -> GuiResult<Self> {
        let style = SoftwareWindowStyle::new(window.clone(), options.transparent)?;
        Ok(Self {
            _style: style,
            bitmap: None,
            window,
            options,
            size: (0, 0),
            clock,
            ticket: None,
            previous_frame: false,
        })
    }

    pub(crate) fn is_frame_paced(&self) -> bool {
        self.clock.as_ref().is_some_and(|clock| clock.available())
    }

    pub(crate) fn frame_ready(&mut self) -> bool {
        self.clock
            .as_ref()
            .is_none_or(|clock| clock.frame_ready(&mut self.ticket))
    }

    pub(crate) fn resize(&mut self, width: u32, height: u32) -> GuiResult<()> {
        if self.size == (width, height) {
            return Ok(());
        }

        let bitmap = if width == 0 || height == 0 {
            None
        } else {
            Some(WindowBitmap::new(width as usize, height as usize)?)
        };

        self.previous_frame = false;
        self.bitmap = bitmap;
        self.size = (width, height);
        Ok(())
    }

    pub(crate) fn render_frame<T>(
        &mut self,
        draw: impl FnOnce(&Canvas, u8) -> GuiResult<T>,
    ) -> GuiResult<T> {
        let bitmap = self
            .bitmap
            .as_mut()
            .ok_or_else(|| io::Error::other("missing software bitmap"))?;
        // A failed draw or present can leave a partially overwritten DIB.
        let age = u8::from(std::mem::take(&mut self.previous_frame));
        let result = draw_window_pixels(self.options, bitmap.pixels_mut(), self.size, |canvas| {
            draw(canvas, age)
        })?;

        if self.options.transparent {
            preserve_hit_targets(bitmap.pixels_mut(), self.window.popup_theme());
        }

        self.window.pre_present_notify();

        if self.options.transparent {
            present_layered_window(
                &self.window,
                bitmap,
                self.size.0 as usize,
                self.size.1 as usize,
            )?;
        } else {
            bitmap.present_opaque(&self.window)?;
        }

        self.previous_frame = true;
        self.ticket = None;
        Ok(result)
    }
}

/// Rasterize one window frame without acquiring a window or DC. Opaque
/// editors may use BGRX; the compositor needs all four channels of a popup.
pub(crate) fn draw_window_pixels<T>(
    options: SurfaceOptions,
    pixels: &mut [u32],
    size: (u32, u32),
    draw: impl FnOnce(&Canvas) -> GuiResult<T>,
) -> GuiResult<T> {
    if present::uses_subpixel_text(options) {
        graphics::draw_opaque_pixels(pixels, size, draw)
    } else {
        graphics::draw_pixels(pixels, size, draw)
    }
}

/// UpdateLayeredWindow hit-tests alpha. Give blank pixels the smallest
/// nonzero alpha so they remain interactive, as with DirectComposition.
/// At alpha 1/255 the only premultiplied neutral colors are black and
/// white. White preserves a light acrylic highlight where black would
/// darken it by a whole channel level. The opaque path skips this scan.
fn preserve_hit_targets(pixels: &mut [u32], popup_theme: Option<WindowTheme>) {
    let hit_pixel = match popup_theme {
        Some(WindowTheme::Light) => 0x0101_0101,
        Some(WindowTheme::Dark) | None => 0x0100_0000,
    };
    for pixel in pixels {
        if *pixel >> 24 == 0 {
            *pixel |= hit_pixel;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blank_layered_pixels_remain_clickable_in_the_popup_theme() {
        for (theme, expected) in [
            (None, 0x0100_0000),
            (Some(WindowTheme::Dark), 0x0100_0000),
            (Some(WindowTheme::Light), 0x0101_0101),
        ] {
            let mut pixels = [0, 0x0100_0000, 0x8064_3210, 0xFFFF_FFFF];
            preserve_hit_targets(&mut pixels, theme);
            assert_eq!(pixels, [expected, 0x0100_0000, 0x8064_3210, 0xFFFF_FFFF]);
        }
    }
}
