//! No-op preference observation for backends without a native subscription.
//!
//! Timing and visual fallbacks belong to the parent. This adapter owns no native
//! resources or worker; callers retain the same observer lifetime contract used
//! by native backends without starting polling or opening hidden windows.

use crate::{
    BackgroundExecutor,
    appearance::theme::{Contrast, Motion},
    host::wake::WakeHandle,
    platform::{
        backend::NativeWindow,
        os::portable::preferences::{self, WindowObserver},
    },
};
use std::rc::Rc;

pub(crate) struct Changes;

impl Changes {
    pub(crate) fn new(_wake: WakeHandle) -> Self {
        Self
    }

    pub(crate) fn start(&mut self, _executor: BackgroundExecutor) {}

    pub(crate) fn refresh(&mut self, _force: bool) {}

    pub(crate) fn visual(&self) -> (Option<Motion>, Option<Contrast>) {
        (Some(preferences::DEFAULT_MOTION), Some(Contrast::Standard))
    }

    pub(crate) fn take_changed(&self) -> bool {
        false
    }

    pub(crate) fn observe_window(&self, _window: NativeWindow) -> Option<WindowObserver> {
        None
    }
}
