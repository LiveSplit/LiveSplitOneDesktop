//! Portable softbuffer surface ownership, rendering and native presentation.
//!
//! Owns the surface/window lifetime, resize and alpha-policy selection from the
//! actual native format. The pixels helper owns conversion; the graphics backend
//! borrows the buffer for drawing and releases it before notification/present.
//! Callers retain the UI-thread window/context and existing creation/teardown order.

use crate::{
    GuiResult, diagnostics,
    graphics::{
        self, Canvas,
        buffers::pixels::{PixelAlpha, prepare_pixels},
    },
    platform::{
        backend::{NativeWindow, OwnedDisplay},
        windowing::NativeWindowOps,
    },
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use softbuffer::{Context, Surface};
use std::{io, num::NonZeroU32};

mod context;
#[cfg(all(test, target_os = "linux"))]
mod x11_tests;

pub(crate) use context::{Presenter as WindowPresenter, RenderContext};

pub(crate) struct Presenter {
    surface: Surface<OwnedDisplay, NativeWindow>,
    window: NativeWindow,
    pixel_alpha: PixelAlpha,
    size: (u32, u32),
    valid_frames: u8,
}

impl Presenter {
    pub(crate) fn new(
        context: &Context<OwnedDisplay>,
        window: NativeWindow,
        transparent: bool,
        preserve_alpha: bool,
    ) -> GuiResult<Self> {
        if transparent {
            // This flag selects Windows composition/layering, now handled by
            // the Windows software presenter. Wayland uses a normal softbuffer
            // surface and preserve_alpha instead; it must not enter the Windows path.
            return Err(io::Error::other("transparent software windows require Windows").into());
        }

        let surface = Surface::new(context, window.clone())?;
        // Use the actual buffer format, not just the windowing system. X11 can
        // create either depth-24 XRGB windows or depth-32 ARGB windows, and a
        // transparency request may fall back to XRGB. Clearing the high byte
        // on an ARGB popup erases even the opaque menu fill and lets desktop
        // content show through it. Wayland's existing ARGB policy is unchanged.
        // Query once here: softbuffer already fetched the X11 window's depth
        // during creation, so this adds no protocol calls to the frame loop.
        let is_wayland = window
            .window_handle()
            .is_ok_and(|handle| matches!(handle.as_raw(), RawWindowHandle::Wayland(_)));
        let uses_alpha = surface.uses_alpha();
        let pixel_alpha = if uses_alpha {
            if preserve_alpha {
                PixelAlpha::Preserve
            } else {
                PixelAlpha::Opaque
            }
        } else {
            PixelAlpha::Unused
        };
        // Log the selected pixel contract once at creation, not in the timer's
        // frame loop. This distinguishes an opaque surface from lost alpha.
        diagnostics::report(format_args!(
            "[rendering] {:?}: direct software rendering (wayland={is_wayland}, uses_alpha={uses_alpha}, preserve_alpha={preserve_alpha}, softbuffer={pixel_alpha:?})",
            window.id()
        ));
        Ok(Self {
            surface,
            window,
            pixel_alpha,
            size: (0, 0),
            valid_frames: 0,
        })
    }

    pub(crate) fn resize(&mut self, width: u32, height: u32) -> GuiResult<()> {
        if self.size == (width, height) {
            return Ok(());
        }

        if let (Some(width), Some(height)) = (NonZeroU32::new(width), NonZeroU32::new(height)) {
            self.surface.resize(width, height)?;
        }

        self.valid_frames = 0;
        self.size = (width, height);
        Ok(())
    }

    pub(crate) fn render_frame<T>(
        &mut self,
        draw: impl FnOnce(&Canvas, u8) -> GuiResult<T>,
    ) -> GuiResult<T> {
        let mut buffer = self.surface.buffer_mut()?;
        // A failed draw may already have overwritten this buffer. Only trust
        // frames presented successfully since the most recent failure or resize.
        let valid_frames = std::mem::take(&mut self.valid_frames);
        let age = buffer.age();
        let age = if self.pixel_alpha.preserves_pixels() && age <= valid_frames {
            age
        } else {
            0
        };
        let result = graphics::draw_pixels(&mut buffer, self.size, |canvas| draw(canvas, age))?;
        prepare_pixels(&mut buffer, self.pixel_alpha);
        self.window.pre_present_notify();
        buffer.present()?;
        self.valid_frames = valid_frames.saturating_add(1);
        Ok(result)
    }
}
