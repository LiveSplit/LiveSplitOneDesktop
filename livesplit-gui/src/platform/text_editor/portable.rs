//! Retained input on platforms that use the GUI's own text editor.

use crate::platform::backend::NativeWindow;
use crate::{
    GuiResult, WakeHandle,
    text_input::{
        editing::Token,
        native::{Candidate, Edit},
    },
};

pub(crate) const SUPPORTED: bool = false;

pub(crate) struct Host;

impl Host {
    pub(crate) fn new() -> Self {
        Self
    }

    pub(crate) fn detach(&mut self) {}

    pub(crate) fn finish_composition(&self) {}

    pub(crate) fn present(
        &mut self,
        _: &NativeWindow,
        _: &WakeHandle,
        _: &[Candidate],
    ) -> GuiResult<bool> {
        Ok(false)
    }

    pub(crate) fn sync(
        &mut self,
        _: &NativeWindow,
        _: &Token,
        _: &Candidate,
        _: &WakeHandle,
    ) -> GuiResult<bool> {
        Ok(false)
    }

    pub(crate) fn pending(&self) -> bool {
        false
    }

    pub(crate) fn drain(&self) -> Option<Edit> {
        None
    }

    pub(crate) fn active(&self) -> bool {
        false
    }
}
