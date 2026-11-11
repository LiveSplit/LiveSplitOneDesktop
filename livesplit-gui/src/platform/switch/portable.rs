//! Retained toggle tracks on platforms without a native switch host.

use crate::platform::backend::NativeWindow;
use crate::{
    GuiResult,
    graphics::Size,
    switch::{Candidate, Slot},
};
use std::rc::Rc;

pub(crate) const SUPPORTED: bool = false;

/// Toggles keep the theme's own track size.
pub(crate) fn track_size() -> Option<Size> {
    None
}

pub(crate) struct Host;

impl Host {
    pub(crate) fn new(_: &NativeWindow) -> Self {
        Self
    }

    pub(crate) fn present(&mut self, _: &[Candidate]) -> GuiResult<bool> {
        Ok(false)
    }

    pub(crate) fn set_input_blocked(&self, _: bool) {}

    pub(crate) fn next_pending_activation(&self) -> Option<Rc<Slot>> {
        None
    }
}
