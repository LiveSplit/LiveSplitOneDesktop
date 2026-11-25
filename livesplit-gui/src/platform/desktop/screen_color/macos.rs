//! AppKit supplies the system loupe, display permissions and Escape handling.
//! Start it on the UI thread. Only the selected sRGB channels cross threads.

use crate::{
    BackgroundExecutor, BackgroundTask,
    graphics::color::editing::ColorValue,
    platform::{backend::NativeWindow, desktop::screen_color::Answer},
};
use block2::RcBlock;
use objc2_app_kit::{NSColor, NSColorSampler, NSColorSpace};
use std::cell::Cell;
use tokio::sync::oneshot;

pub(crate) fn pick_color(
    _: &NativeWindow,
    executor: &BackgroundExecutor,
) -> BackgroundTask<Answer> {
    let (send, receive) = oneshot::channel();
    let slot = Cell::new(Some(send));
    let handler = RcBlock::new(move |color: *mut NSColor| {
        // SAFETY: AppKit supplies either nil for cancellation or a live NSColor
        // for the duration of this main-thread callback. Convert before reading RGB.
        let answer = unsafe { color.as_ref() }
            .map(|color| {
                let rgb = color
                    .colorUsingColorSpace(&NSColorSpace::sRGBColorSpace())
                    .ok_or_else(|| {
                        "AppKit could not convert the sampled color to sRGB".to_owned()
                    })?;
                Ok(ColorValue::new(
                    rgb.redComponent() as f32,
                    rgb.greenComponent() as f32,
                    rgb.blueComponent() as f32,
                    1.0,
                ))
            })
            .transpose();
        if let Some(send) = slot.take() {
            // A closed receiver means the originating runner has gone away.
            let _ = send.send(answer);
        }
    });
    // SAFETY: The runner starts sampling on the AppKit thread. AppKit retains
    // its sampler and copies this block until selection or cancellation.
    unsafe { NSColorSampler::new().showSamplerWithSelectionHandler(&handler) };
    executor.spawn(async move { receive.await.map_err(|e| e.to_string())? })
}
