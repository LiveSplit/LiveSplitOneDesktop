//! CPU raster surfaces on WIC bitmaps, and drawing into a presenter's
//! borrowed pixel buffer.
//!
//! Direct2D rasterizes into a WIC bitmap with its software renderer, which
//! needs neither a GPU nor a window, so tests and offscreen rendering stay
//! hermetic. WIC owns the bitmap's memory; reading it locks the bitmap after
//! the canvas ends its drawing session.

use crate::{
    error::GuiResult,
    graphics::{
        AlphaType, Canvas, Color, ColorType, Image, ImageInfo,
        direct2d::{self, factories, image},
    },
};
use windows::{
    Win32::Graphics::{
        Direct2D::{
            Common::{
                D2D1_ALPHA_MODE, D2D1_ALPHA_MODE_IGNORE, D2D1_ALPHA_MODE_PREMULTIPLIED,
                D2D1_PIXEL_FORMAT,
            },
            D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_CPU_READ, D2D1_BITMAP_PROPERTIES1,
            D2D1_FEATURE_LEVEL_DEFAULT, D2D1_MAP_OPTIONS_READ, D2D1_RENDER_TARGET_PROPERTIES,
            D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_RENDER_TARGET_USAGE_NONE, ID2D1Bitmap1,
            ID2D1DeviceContext,
        },
        Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
        Imaging::{
            GUID_WICPixelFormat32bppBGR, GUID_WICPixelFormat32bppPBGRA, IWICBitmap, IWICBitmapLock,
            WICBitmapLockRead, WICRect,
        },
    },
    core::{GUID, Interface, Result},
};

/// Bytes per native BGRX or premultiplied BGRA pixel.
const BYTES_PER_PIXEL: usize = 4;

/// A CPU surface that owns its pixels, in the native 32-bit order with
/// premultiplied alpha.
pub struct Surface {
    // The canvas's render target draws into the bitmap; drop it first.
    canvas: Canvas,
    bitmap: IWICBitmap,
    width: i32,
    height: i32,
}

pub mod surfaces {
    //! Constructors for raster [`Surface`]s.

    use crate::graphics::{
        Color,
        direct2d::{
            self, factories,
            surface::{RasterFormat, Surface, raster_canvas},
        },
    };
    use windows::Win32::Graphics::Imaging::WICBitmapCacheOnDemand;

    /// A zero-initialized (transparent) surface of `width` × `height` pixels,
    /// or `None` for empty or oversized dimensions.
    pub fn raster_n32_premul((width, height): (i32, i32)) -> Option<Surface> {
        let (columns, rows) = (u32::try_from(width).ok()?, u32::try_from(height).ok()?);
        if columns == 0 || rows == 0 {
            return None;
        }

        // SAFETY: Creating a bitmap from plain dimensions has no preconditions.
        let bitmap = direct2d::reported(
            unsafe {
                factories().wic.CreateBitmap(
                    columns,
                    rows,
                    &RasterFormat::PREMULTIPLIED.wic,
                    WICBitmapCacheOnDemand,
                )
            },
            "create a raster surface",
        )?;
        let canvas = direct2d::reported(
            raster_canvas(&bitmap, RasterFormat::PREMULTIPLIED),
            "draw on a raster surface",
        )?;
        // WIC does not promise zeroed memory; Skia's raster surfaces start
        // transparent.
        canvas.clear(Color::TRANSPARENT);
        Some(Surface {
            canvas,
            bitmap,
            width,
            height,
        })
    }
}

/// WIC's storage and Direct2D's interpretation must agree. BGRX has the
/// same stride as premultiplied BGRA, but its fourth byte is unused by GDI.
#[derive(Clone, Copy)]
struct RasterFormat {
    wic: GUID,
    alpha: D2D1_ALPHA_MODE,
}

impl RasterFormat {
    const PREMULTIPLIED: Self = Self {
        wic: GUID_WICPixelFormat32bppPBGRA,
        alpha: D2D1_ALPHA_MODE_PREMULTIPLIED,
    };

    const OPAQUE: Self = Self {
        wic: GUID_WICPixelFormat32bppBGR,
        alpha: D2D1_ALPHA_MODE_IGNORE,
    };
}

/// A canvas whose software render target draws into `bitmap`.
fn raster_canvas(bitmap: &IWICBitmap, format: RasterFormat) -> Result<Canvas> {
    let properties = D2D1_RENDER_TARGET_PROPERTIES {
        r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: format.alpha,
        },
        // One unit per pixel, like Skia's raster surfaces.
        dpiX: 96.0,
        dpiY: 96.0,
        usage: D2D1_RENDER_TARGET_USAGE_NONE,
        minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
    };
    // SAFETY: The bitmap is live and has a format Direct2D can target.
    let target = unsafe {
        factories()
            .d2d
            .CreateWicBitmapRenderTarget(bitmap, &properties)?
    };
    let context: ID2D1DeviceContext = target.cast()?;
    Ok(Canvas::new(
        context,
        Some(bitmap.clone()),
        format.alpha == D2D1_ALPHA_MODE_IGNORE,
    ))
}

impl Surface {
    /// The surface's canvas. Its transform and clip persist between calls.
    pub fn canvas(&mut self) -> &Canvas {
        &self.canvas
    }

    pub fn width(&self) -> i32 {
        self.width
    }

    pub fn height(&self) -> i32 {
        self.height
    }

    /// Direct read access to the pixels drawn so far.
    pub fn peek_pixels(&mut self) -> Option<Pixmap<'_>> {
        direct2d::reported(self.canvas.end_draw(), "finish drawing a raster surface")?;
        let lock = direct2d::reported(
            lock(&self.bitmap, self.width, self.height),
            "read a raster surface",
        )?;
        Pixmap::new(lock, self.width, self.height)
    }

    /// An immutable copy of the current contents.
    pub fn image_snapshot(&mut self) -> Image {
        let info = ImageInfo::new_n32_premul((self.width, self.height));
        let row_bytes = info.min_row_bytes();
        let mut pixels = vec![0; info.compute_min_byte_size()];
        let read = self.read_pixels(&info, &mut pixels, row_bytes, (0, 0));
        debug_assert!(read, "a surface can always read its own pixels");
        Image::from_pixels(&info, &pixels, row_bytes)
            .expect("a surface's dimensions describe a valid image")
    }

    /// Copy pixels starting at `origin`, converted to `info`'s format.
    pub fn read_pixels(
        &mut self,
        info: &ImageInfo,
        pixels: &mut [u8],
        row_bytes: usize,
        origin: (i32, i32),
    ) -> bool {
        self.canvas.read_pixels(info, pixels, row_bytes, origin)
    }
}

fn lock(bitmap: &IWICBitmap, width: i32, height: i32) -> Result<IWICBitmapLock> {
    let area = WICRect {
        X: 0,
        Y: 0,
        Width: width,
        Height: height,
    };
    // SAFETY: The area lies within the bitmap; the lock keeps it alive.
    unsafe { bitmap.Lock(&area, WICBitmapLockRead.0 as u32) }
}

/// The locked rows of a bitmap.
fn locked_bytes(lock: &IWICBitmapLock) -> Result<(&[u8], usize)> {
    let mut size = 0;
    let mut data = std::ptr::null_mut();
    // SAFETY: The lock is live; WIC returns its buffer and size.
    unsafe { lock.GetDataPointer(&mut size, &mut data)? };
    // SAFETY: As above.
    let stride = unsafe { lock.GetStride()? } as usize;
    // SAFETY: WIC keeps `size` bytes at `data` valid while the lock lives,
    // which the returned borrow cannot outlive.
    let bytes = unsafe { std::slice::from_raw_parts(data, size as usize) };
    Ok((bytes, stride))
}

/// Copy the bitmap's pixels from `origin` into `pixels` in `info`'s format,
/// like Skia's `read_pixels`: only the part that overlaps the bitmap is
/// written, and nothing when there is no overlap.
pub(crate) fn read_wic_pixels(
    bitmap: &IWICBitmap,
    info: &ImageInfo,
    pixels: &mut [u8],
    row_bytes: usize,
    origin: (i32, i32),
) -> bool {
    // SAFETY: The bitmap is live.
    let size = unsafe {
        let (mut width, mut height) = (0, 0);
        bitmap
            .GetSize(&mut width, &mut height)
            .map(|()| (width as i32, height as i32))
    };
    let Some((width, height)) = direct2d::reported(size, "measure a raster surface") else {
        return false;
    };

    let Some(lock) = direct2d::reported(lock(bitmap, width, height), "read a raster surface")
    else {
        return false;
    };
    let Some((source, stride)) =
        direct2d::reported(locked_bytes(&lock), "read raster surface pixels")
    else {
        return false;
    };

    copy_pixels(
        source,
        stride,
        (width, height),
        info,
        pixels,
        row_bytes,
        origin,
    )
}

/// Read back a GPU canvas's target like [`read_wic_pixels`], through a
/// CPU-readable copy of the target bitmap. Only tests use this as an oracle;
/// presentation never reads pixels back.
pub(crate) fn read_target_pixels(
    context: &ID2D1DeviceContext,
    info: &ImageInfo,
    pixels: &mut [u8],
    row_bytes: usize,
    origin: (i32, i32),
) -> bool {
    // SAFETY: The context is live and outside a drawing session; every
    // object created here belongs to its device and is released on return.
    unsafe {
        let Some(target) = direct2d::reported(
            context
                .GetTarget()
                .and_then(|target| target.cast::<ID2D1Bitmap1>()),
            "read a canvas's target",
        ) else {
            return false;
        };

        let size = target.GetPixelSize();
        let properties = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: target.GetPixelFormat(),
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
            ..Default::default()
        };
        let Some(staging) = direct2d::reported(
            context.CreateBitmap(size, None, 0, &properties),
            "create a readback bitmap",
        ) else {
            return false;
        };

        if direct2d::reported(
            staging.CopyFromBitmap(None, &target, None),
            "copy a canvas's target",
        )
        .is_none()
        {
            return false;
        }

        let Some(mapped) =
            direct2d::reported(staging.Map(D2D1_MAP_OPTIONS_READ), "map a readback bitmap")
        else {
            return false;
        };
        let stride = mapped.pitch as usize;
        // The mapping holds `height` rows of `pitch` bytes until Unmap.
        let source = std::slice::from_raw_parts(mapped.bits, stride * size.height as usize);
        let copied = copy_pixels(
            source,
            stride,
            (size.width as i32, size.height as i32),
            info,
            pixels,
            row_bytes,
            origin,
        );
        if let Err(error) = staging.Unmap() {
            crate::diagnostics::report(format_args!(
                "[rendering] Cannot unmap a Direct2D readback bitmap: {error}"
            ));
        }
        copied
    }
}

/// Copy premultiplied BGRA `source` rows (`stride` bytes apart, `size`
/// pixels) from `(x, y)` into `pixels` in `info`'s format. Only the overlap
/// is written; `false` when there is none or the arguments do not fit.
fn copy_pixels(
    source: &[u8],
    stride: usize,
    (source_width, source_height): (i32, i32),
    info: &ImageInfo,
    pixels: &mut [u8],
    row_bytes: usize,
    (x, y): (i32, i32),
) -> bool {
    let (width, height) = info.dimensions();
    if width <= 0 || height <= 0 || row_bytes < info.min_row_bytes() {
        return false;
    }

    let left = x.max(0);
    let top = y.max(0);
    let right = (x + width).min(source_width);
    let bottom = (y + height).min(source_height);
    if left >= right || top >= bottom {
        return false;
    }

    if pixels.len() < row_bytes * (height as usize - 1) + info.min_row_bytes() {
        return false;
    }

    for row in top..bottom {
        let source_row = &source[row as usize * stride..];
        let target_row = &mut pixels[(row - y) as usize * row_bytes..];
        for column in left..right {
            let from = column as usize * BYTES_PER_PIXEL;
            let to = (column - x) as usize * BYTES_PER_PIXEL;
            let [b, g, r, a] = source_row[from..from + BYTES_PER_PIXEL]
                .try_into()
                .expect("the slice has one pixel");
            let [b, g, r, a] = match info.alpha_type() {
                AlphaType::Premul => [b, g, r, a],
                AlphaType::Unpremul => image::unpremultiply([b, g, r, a]),
                AlphaType::Opaque => [b, g, r, u8::MAX],
            };
            let converted = match info.color_type() {
                ColorType::BGRA8888 => [b, g, r, a],
                ColorType::RGBA8888 => [r, g, b, a],
            };
            target_row[to..to + BYTES_PER_PIXEL].copy_from_slice(&converted);
        }
    }

    true
}

/// A borrowed view of a surface's pixels.
pub struct Pixmap<'a> {
    // Keeps the bitmap locked while `bytes` borrows its memory.
    _lock: IWICBitmapLock,
    bytes: &'a [u8],
    row_bytes: usize,
    width: i32,
    height: i32,
}

impl Pixmap<'_> {
    fn new(lock: IWICBitmapLock, width: i32, height: i32) -> Option<Self> {
        let (bytes, row_bytes) =
            direct2d::reported(locked_bytes(&lock), "read raster surface pixels")?;
        // SAFETY: The bytes stay valid while the lock lives, and the pixmap
        // owns the lock; the lifetime is tied to the borrowed surface, which
        // cannot draw (and so cannot unlock or reallocate) meanwhile.
        let bytes = unsafe { std::slice::from_raw_parts(bytes.as_ptr(), bytes.len()) };
        Some(Self {
            _lock: lock,
            bytes,
            row_bytes,
            width,
            height,
        })
    }

    /// The raw rows, including any row padding, or `None` without storage.
    pub fn bytes(&self) -> Option<&[u8]> {
        Some(self.bytes)
    }

    pub fn row_bytes(&self) -> usize {
        self.row_bytes
    }

    pub fn width(&self) -> i32 {
        self.width
    }

    pub fn height(&self) -> i32 {
        self.height
    }

    /// The unpremultiplied color of one pixel.
    pub fn get_color(&self, (x, y): (i32, i32)) -> Color {
        let offset = y as usize * self.row_bytes + x as usize * BYTES_PER_PIXEL;
        let pixel: [u8; 4] = self.bytes[offset..offset + BYTES_PER_PIXEL]
            .try_into()
            .expect("the slice has one pixel");
        let [b, g, r, a] = image::unpremultiply(pixel);
        Color::from_argb(a, r, g, b)
    }
}

/// Render a frame with grayscale text into a presenter's premultiplied BGRA pixels.
pub(crate) fn draw_pixels<T>(
    pixels: &mut [u32],
    size: (u32, u32),
    draw: impl FnOnce(&Canvas) -> GuiResult<T>,
) -> GuiResult<T> {
    draw_raster_pixels(pixels, size, RasterFormat::PREMULTIPLIED, draw)
}

/// Draw with system-tuned ClearType into an opaque GDI buffer. Callers
/// present the BGR channels only; the fourth byte has no alpha meaning.
pub(crate) fn draw_opaque_pixels<T>(
    pixels: &mut [u32],
    size: (u32, u32),
    draw: impl FnOnce(&Canvas) -> GuiResult<T>,
) -> GuiResult<T> {
    draw_raster_pixels(pixels, size, RasterFormat::OPAQUE, draw)
}

/// WIC cannot render into memory it does not own, so the pixels are copied
/// into a bitmap before drawing and back afterwards: two copies of the frame,
/// which only the GDI software fallback pays.
fn draw_raster_pixels<T>(
    pixels: &mut [u32],
    size: (u32, u32),
    format: RasterFormat,
    draw: impl FnOnce(&Canvas) -> GuiResult<T>,
) -> GuiResult<T> {
    let stride = size.0 * BYTES_PER_PIXEL as u32;
    let bytes: &mut [u8] = bytemuck::cast_slice_mut(pixels);
    // SAFETY: `bytes` holds `size.1` rows of `stride` bytes; WIC copies them.
    let bitmap = unsafe {
        factories().wic.CreateBitmapFromMemory(
            size.0,
            size.1,
            &format.wic,
            stride,
            &bytes[..(stride * size.1) as usize],
        )?
    };

    let result = {
        let canvas = raster_canvas(&bitmap, format)?;
        let result = draw(&canvas)?;
        canvas.end_draw()?;
        result
    };

    // SAFETY: The target buffer holds the whole bitmap at this stride.
    unsafe { bitmap.CopyPixels(std::ptr::null(), stride, bytes)? };
    Ok(result)
}

#[cfg(test)]
mod tests {
    use crate::graphics::{
        AlphaType, Color, ColorType, ImageInfo, draw_opaque_pixels, draw_pixels,
    };

    #[test]
    fn opaque_raster_readback_ignores_the_unused_dib_byte() {
        let mut pixels = [u32::from_ne_bytes([51, 34, 17, 0])];
        draw_opaque_pixels(&mut pixels, (1, 1), |canvas| {
            for alpha in [AlphaType::Premul, AlphaType::Unpremul, AlphaType::Opaque] {
                let info = ImageInfo::new((1, 1), ColorType::RGBA8888, alpha);
                let mut rgba = [0; 4];
                assert!(canvas.read_pixels(&info, &mut rgba, info.min_row_bytes(), (0, 0)));
                assert_eq!(rgba, [17, 34, 51, 255]);
            }
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn raster_writes_bgra_directly_and_retains_premultiplied_alpha() {
        let mut pixels = [0; 4];

        for (color, expected) in [
            (Color::from_argb(255, 17, 34, 51), [51, 34, 17, 255]),
            (Color::from_argb(128, 255, 0, 0), [0, 0, 128, 128]),
            (Color::TRANSPARENT, [0, 0, 0, 0]),
        ] {
            draw_pixels(&mut pixels, (2, 2), |canvas| {
                canvas.clear(color);
                Ok(())
            })
            .unwrap();
            assert!(pixels.iter().all(|pixel| pixel.to_ne_bytes() == expected));
        }
    }
}
