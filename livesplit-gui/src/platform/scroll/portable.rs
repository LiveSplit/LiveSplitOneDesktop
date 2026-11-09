//! Retained scrolling on platforms without a native viewport host.

use crate::{
    GuiResult,
    graphics::{Point, Rect},
};
use std::rc::Rc;
use winit::window::Window;

pub(crate) const SUPPORTED: bool = false;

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
    pub(crate) fn new(_: &Input, _: &Rc<dyn Window>) -> Self {
        Self
    }

    pub(crate) fn register(&self, _: usize) -> GuiResult<Option<Region>> {
        Ok(None)
    }

    pub(crate) fn set_input_blocked(&self, _: bool) {}
}

pub(crate) struct Region;

impl Region {
    pub(crate) fn configure(&self, _: Rect, _: (f32, f32)) {}

    pub(crate) fn set_clip(&self, _: Rect) {}

    pub(crate) fn offset(&self) -> Point {
        Point::default()
    }

    pub(crate) fn move_to(&self, _: Point) {}
}
