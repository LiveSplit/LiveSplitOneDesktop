//! Couples the native owner to the restricted view lent to window content.
//! The runner keeps this pair. Both handles share one UI-thread adapter,
//! allocated on registration. Lending or duplicating the content view for event
//! dispatch only borrows it or increments a reference count.

use crate::{
    GuiResult, ResizeDirection, Window, WindowId,
    host::window::ContentWindowOps,
    platform::{
        backend::NativeWindow,
        window::{window_known_surface_screen_position, window_surface_screen_position},
        windowing::NativeWindowOps,
    },
};
use dpi::{LogicalPosition, PhysicalPosition, PhysicalSize};
use std::{ops::Deref, rc::Rc};

pub(crate) struct WindowHandle {
    native: Rc<ContentWindow>,
    view: Window,
}

impl WindowHandle {
    pub(crate) fn new(window: NativeWindow) -> Self {
        let native = Rc::new(ContentWindow(window));
        let view = Window::new(native.clone());
        Self { native, view }
    }

    pub(crate) fn native(&self) -> &NativeWindow {
        &self.native.0
    }
}

impl Deref for WindowHandle {
    type Target = Window;

    fn deref(&self) -> &Window {
        &self.view
    }
}

struct ContentWindow(NativeWindow);

impl ContentWindowOps for ContentWindow {
    fn text_drag_source(&self) -> Option<&dyn crate::TextDragSource> {
        self.0.text_drag_source()
    }

    fn title(&self) -> String {
        self.0.title()
    }

    fn id(&self) -> WindowId {
        self.0.id()
    }

    fn scale_factor(&self) -> f64 {
        self.0.scale_factor()
    }

    fn surface_size(&self) -> PhysicalSize<u32> {
        self.0.surface_size()
    }

    fn drag_window(&self) -> GuiResult<()> {
        self.0.drag_window()
    }

    fn drag_resize_window(&self, direction: ResizeDirection) -> GuiResult<()> {
        self.0.drag_resize_window(direction)
    }

    fn surface_screen_position(&self) -> PhysicalPosition<i32> {
        window_surface_screen_position(&self.0)
    }

    fn known_surface_screen_position(&self) -> Option<PhysicalPosition<i32>> {
        window_known_surface_screen_position(&self.0)
    }

    fn popup_parent_position(&self) -> Option<LogicalPosition<f64>> {
        self.0.popup_parent_position()
    }

    fn popup_area(&self) -> Option<(PhysicalPosition<i32>, PhysicalSize<u32>)> {
        self.0.popup_area().known()
    }
}
