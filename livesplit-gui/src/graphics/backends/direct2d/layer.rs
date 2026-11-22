//! Immutable device-pixel layers for a window's raster or GPU canvas.
//! The caller owns the entire destination, selects the regions to replace and
//! rebuilds on a device change. No GPU texture is read back to the CPU.

use crate::graphics::{AutoCanvasRestore, Canvas, Color, IRect, backends::direct2d, surfaces};
use std::ops::Range;
use windows::{
    Win32::Graphics::{
        Direct2D::{
            Common::{D2D_RECT_F, D2D_SIZE_U},
            D2D1_COMPATIBLE_RENDER_TARGET_OPTIONS_NONE, D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
            D2D1_PRIMITIVE_BLEND_COPY, ID2D1Bitmap, ID2D1Device,
        },
        Imaging::{IWICBitmap, WICBitmapLockWrite, WICRect},
    },
    core::{Interface, Result},
};

/// A snapshot of a window layer in physical pixels. GPU snapshots belong to one device.
pub struct CachedLayer {
    size: (i32, i32),
    storage: Storage,
}

enum Storage {
    Raster(IWICBitmap),
    Device(ID2D1Device, ID2D1Bitmap),
}

impl CachedLayer {
    /// Paint a transparent layer using the destination's rasterizer. A WIC
    /// bitmap can be copied to next frame's WIC target even when its Direct2D
    /// context is new. A GPU bitmap stays in its originating resource domain.
    pub fn record(canvas: &Canvas, size: (i32, i32), draw: impl FnOnce(&Canvas)) -> Option<Self> {
        if size.0 <= 0 || size.1 <= 0 {
            return None;
        }
        let storage = if canvas.raster_bitmap().is_some() {
            let mut surface = surfaces::raster_n32_premul(size)?;
            let layer = surface.canvas();
            draw(layer);
            direct2d::reported(layer.end_draw(), "finish a cached raster layer")?;
            Storage::Raster(layer.raster_bitmap()?.clone())
        } else {
            direct2d::reported(
                Self::record_device(canvas, size, draw),
                "record a cached device layer",
            )?
        };
        Some(Self { size, storage })
    }

    fn record_device(
        canvas: &Canvas,
        size: (i32, i32),
        draw: impl FnOnce(&Canvas),
    ) -> Result<Storage> {
        let pixels = D2D_SIZE_U {
            width: size.0 as u32,
            height: size.1 as u32,
        };
        // SAFETY: The compatible target inherits its parent's format, device
        // and 96 dpi. The canvas draws synchronously and ends its session
        // before the immutable bitmap is used as a source on the parent.
        let (target, device) = unsafe {
            (
                canvas.context().CreateCompatibleRenderTarget(
                    None,
                    Some(&pixels),
                    None,
                    D2D1_COMPATIBLE_RENDER_TARGET_OPTIONS_NONE,
                )?,
                canvas.context().GetDevice()?,
            )
        };
        let layer = Canvas::new(target.cast()?, None, false);
        layer.clear(Color::TRANSPARENT);
        draw(&layer);
        layer.end_draw()?;
        // SAFETY: The live compatible target has finished drawing.
        Ok(Storage::Device(device, unsafe { target.GetBitmap()? }))
    }

    /// Copy the specified physical rows, replacing alpha as well as color.
    /// Rows are clipped to the layer. A lost or replaced target can be repainted directly.
    pub fn restore(&self, canvas: &Canvas, rows: Range<i32>) -> bool {
        self.restore_rect(canvas, IRect::new(0, rows.start, self.size.0, rows.end))
    }

    /// Replace a physical pixel rectangle with its original color and alpha.
    /// Clips to the recorded layer. Returns false if the target needs a full repaint.
    pub fn restore_rect(&self, canvas: &Canvas, rect: IRect) -> bool {
        let Some(rect) = rect.intersection(IRect::new(0, 0, self.size.0, self.size.1)) else {
            return true;
        };
        match (&self.storage, canvas.raster_bitmap()) {
            (Storage::Raster(source), Some(target)) => {
                let rect = WICRect {
                    X: rect.left,
                    Y: rect.top,
                    Width: rect.width(),
                    Height: rect.height(),
                };
                direct2d::reported(
                    copy_rect(canvas, source, target, rect),
                    "restore a cached raster rectangle",
                )
                .is_some()
            }
            (Storage::Device(device, bitmap), None) => {
                // SAFETY: The canvas owns this context for the duration of the call.
                let Some(current) = direct2d::reported(
                    unsafe { canvas.context().GetDevice() },
                    "identify layer destination",
                ) else {
                    return false;
                };
                if current != *device {
                    return false;
                }
                let canvas = AutoCanvasRestore::guard(canvas, true);
                canvas.reset_matrix();
                canvas.prepare_copy();
                let context = canvas.context();
                let rect = D2D_RECT_F {
                    left: rect.left as f32,
                    top: rect.top as f32,
                    right: rect.right as f32,
                    bottom: rect.bottom as f32,
                };
                // SAFETY: Both resources belong to the same device. The source
                // and destination rectangles are equal, integral and in bounds.
                // Restore the blend immediately for subsequent scene elements.
                unsafe {
                    let previous = context.GetPrimitiveBlend();
                    context.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_COPY);
                    context.DrawBitmap(
                        bitmap,
                        Some(&rect),
                        1.0,
                        D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
                        Some(&rect),
                        None,
                    );
                    context.SetPrimitiveBlend(previous);
                }
                true
            }
            _ => false,
        }
    }
}

fn copy_rect(
    canvas: &Canvas,
    source: &IWICBitmap,
    target: &IWICBitmap,
    rect: WICRect,
) -> Result<()> {
    canvas.end_draw()?;
    // SAFETY: WIC validates the rectangle. The write lock owns its pixel
    // memory until after CopyPixels returns; no drawing session is active.
    unsafe {
        let lock = target.Lock(&rect, WICBitmapLockWrite.0 as u32)?;
        let stride = lock.GetStride()?;
        let (mut count, mut ptr) = (0, std::ptr::null_mut());
        lock.GetDataPointer(&mut count, &mut ptr)?;
        source.CopyPixels(
            &rect,
            stride,
            std::slice::from_raw_parts_mut(ptr, count as usize),
        )
    }
}
