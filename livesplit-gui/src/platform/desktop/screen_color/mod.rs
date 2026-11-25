//! User-initiated, cancellable screen color selection. Each backend returns
//! opaque sRGB, cancellation, or a diagnostic through the runner's executor.
//! Only a completed selection leaves the native sampler.

use crate::graphics::color::editing::ColorValue;

pub(crate) type Answer = Result<Option<ColorValue>, String>;

cfg_select! {
    target_os = "windows" => {
        mod windows;
        pub(crate) use windows::pick_color;
    }
    target_os = "macos" => {
        mod macos;
        pub(crate) use macos::pick_color;
    }
    target_os = "linux" => {
        pub(crate) use crate::platform::desktop::portal::pick_color;
    }
}
