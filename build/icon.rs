//! Rasterize the LiveSplit artwork for desktop consumers at build time. Windows
//! resource compilation and macOS packaging consume files from Cargo's OUT_DIR.

use image::{
    ExtendedColorType,
    codecs::ico::{IcoEncoder, IcoFrame},
};
use resvg::{tiny_skia, usvg};
use std::{env, error::Error, fs, io::BufWriter, path::PathBuf};

// The master artwork is LiveSplit/LiveSplit's res/Icon.svg, also used in the
// livesplit-core README. Keeping it local makes icon generation work offline.
const SOURCE: &str = "src/icon.svg";
// ICO encodes 256 pixels as zero in its one-byte dimension fields. Finder's
// largest standard representation is 512 points at double resolution.
const ICO_MAX: u32 = 256;
const DESKTOP_SIZE: u32 = 1024;

pub fn generate() -> Result<(), Box<dyn Error>> {
    println!("cargo:rerun-if-changed={SOURCE}");
    let tree = usvg::Tree::from_data(&fs::read(SOURCE)?, &usvg::Options::default())?;
    let out = PathBuf::from(env::var_os("OUT_DIR").ok_or("Cargo did not provide OUT_DIR")?);
    let windows = env::var("CARGO_CFG_TARGET_OS")? == "windows";
    let size = if windows { ICO_MAX } else { DESKTOP_SIZE };
    let png = render_png(&tree, size)?;
    fs::write(out.join("app-icon.png"), &png)?;

    if windows {
        // Rasterize the smaller frames at their actual device sizes. Reuse
        // the already encoded largest frame when assembling the icon group.
        let mut frames = Vec::new();
        for size in [16, 24, 32, 48, 64, 128] {
            frames.push(IcoFrame::with_encoded(
                render_png(&tree, size)?,
                size,
                size,
                ExtendedColorType::Rgba8,
            )?);
        }
        frames.push(IcoFrame::with_encoded(
            png,
            ICO_MAX,
            ICO_MAX,
            ExtendedColorType::Rgba8,
        )?);

        let ico = out.join("window-icon.ico");
        let mut writer = BufWriter::new(fs::File::create(&ico)?);
        IcoEncoder::new(&mut writer).encode_images(&frames)?;
        std::io::Write::flush(&mut writer)?;
        drop(writer);
        winres::WindowsResource::new()
            .set_icon(ico.to_str().ok_or("non-Unicode ICO path")?)
            .compile()?;
    }
    Ok(())
}

fn render_png(tree: &usvg::Tree, pixels: u32) -> Result<Vec<u8>, Box<dyn Error>> {
    // The artwork's viewBox is rectangular. Fit it inside the square without
    // stretching it and keep the remaining pixels transparent on both axes.
    let side = pixels as f32;
    let viewport = tree.size();
    let scale = side / viewport.width().max(viewport.height());
    let origin_x = (side - scale * viewport.width()) / 2.0;
    let origin_y = (side - scale * viewport.height()) / 2.0;
    let transform = tiny_skia::Transform::from_row(scale, 0.0, 0.0, scale, origin_x, origin_y);
    let mut pixmap =
        tiny_skia::Pixmap::new(pixels, pixels).ok_or("invalid application icon size")?;
    resvg::render(tree, transform, &mut pixmap.as_mut());
    Ok(pixmap.encode_png()?)
}
