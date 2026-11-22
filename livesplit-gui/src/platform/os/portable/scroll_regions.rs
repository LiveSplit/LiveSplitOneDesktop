//! Retained scrolling on platforms without a native viewport host.

use crate::{
    GuiResult,
    host::scroll::{Region, RegionHost},
    platform::backend::NativeWindow,
};

#[derive(Clone)]
pub(crate) struct Input;

impl Input {
    pub(crate) fn new() -> Self {
        Self
    }
}

#[derive(Clone)]
pub(crate) struct Host;

impl Host {
    pub(crate) fn new(_: &Input, _: &NativeWindow) -> Self {
        Self
    }

    pub(crate) fn set_input_blocked(&self, _: bool) {}
}

impl RegionHost for Host {
    fn register(&self, _: usize) -> GuiResult<Option<Box<dyn Region>>> {
        Ok(None)
    }
}
