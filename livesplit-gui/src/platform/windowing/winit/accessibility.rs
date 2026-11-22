//! AccessKit owns native accessibility integration for winit windows. The runner
//! publishes their trees and must drop each adapter before its window.

use crate::platform::backend::NativeWindow;
pub(crate) use accesskit_xplat::Adapter;
use accesskit_xplat::EventHandler;
use raw_window_handle::{HandleError, HasWindowHandle};
use std::sync::Arc;

pub(crate) fn attach(
    window: &NativeWindow,
    handler: Arc<dyn EventHandler>,
) -> Result<Adapter, HandleError> {
    Ok(Adapter::with_combined_handler(
        window.window_handle()?.as_raw(),
        handler,
    ))
}
