//! Desktop test support: a hidden native window for content tests.
//!
//! Some content behavior (tooltips and popups opened from pointer input) needs
//! a live native window to anchor to. Applications cannot create one without
//! naming the windowing backend, so the GUI lends them one here. This owns a
//! private event loop for the duration of the test; it is for tests marked
//! `#[ignore]` that run alone with a desktop available, never for production.

use crate::{
    GuiResult, Window, WindowDefinition, WindowId, WindowKey,
    platform::windowing::{
        EventHandler, EventLoopOps, SurfaceRequirements, WindowEvent, WindowSpec,
        handles::WindowHandle,
        win32::{EventLoop, event_loop::run},
    },
};
use std::{cell::RefCell, rc::Rc};

type Test = Box<dyn FnOnce(&WindowHandle)>;

/// The key of the test's window. Nothing else runs in the private loop, so
/// any key is unique.
const TEST_WINDOW: WindowKey = WindowKey::new(0);

struct Probe {
    test: Option<Test>,
    // The window's creation error, reported after the loop returns.
    error: Rc<RefCell<Option<String>>>,
}

impl EventHandler for Probe {
    fn resumed(&mut self, _: &EventLoop) {}

    fn surfaces_ready(&mut self, event_loop: &EventLoop) {
        if let Some(test) = self.test.take() {
            let definition = WindowDefinition::new(TEST_WINDOW, "");
            let spec = WindowSpec {
                definition: &definition,
                owner: None,
                transparent: false,
                surface: SurfaceRequirements::default(),
            };

            match event_loop.create_window(&spec) {
                Ok(native) => test(&WindowHandle::new(native)),
                Err(error) => *self.error.borrow_mut() = Some(error.to_string()),
            }
        }

        event_loop.exit();
    }

    fn surfaces_lost(&mut self) {}

    fn about_to_wait(&mut self, _: &EventLoop) {}

    fn window_event(&mut self, _: &EventLoop, _: WindowId, _: WindowEvent) {}

    fn wake(&mut self, _: &EventLoop) {}

    fn key_binding(&mut self, _: &EventLoop, _: WindowId, _: &str) {}
}

/// Run `test` with a hidden native window on a private event loop, then close
/// both. Test assertions inside `test` fail the calling test as usual. Any
/// thread may run it; the calling thread becomes the loop's UI thread.
#[doc(hidden)]
pub fn run_with_hidden_window(test: impl FnOnce(&Window) + 'static) -> GuiResult<()> {
    with_hidden_native_window(move |window| test(window))
}

// Internal desktop fixtures may also mount native controls on the test window.
pub(crate) fn with_hidden_native_window(
    test: impl FnOnce(&WindowHandle) + 'static,
) -> GuiResult<()> {
    let error = Rc::new(RefCell::new(None));
    let probe = Probe {
        test: Some(Box::new(test)),
        error: error.clone(),
    };

    run(false, |_| Ok(probe))?;

    match error.take() {
        Some(error) => Err(error.into()),
        None => Ok(()),
    }
}
