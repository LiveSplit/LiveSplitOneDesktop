//! Helpers for isolated Windows event-loop tests. The caller supplies the
//! scenario and owns any runner or presenter it exercises inside the loop.

use crate::{
    WindowDefinition, WindowId, WindowKey,
    platform::{
        backend::{self, EventLoop as RunnerEventLoop, NativeWindow},
        windowing::{
            EventHandler, EventLoopOps, SurfaceRequirements, WindowEvent as GuiWindowEvent,
            WindowSpec,
        },
    },
};
use dpi::PhysicalSize;
use std::{cell::Cell, rc::Rc};

/// The key of helper windows the harnesses create beside the fixture
/// application's own windows (whose keys are small), so the two never meet.
pub(crate) const HELPER_WINDOW: WindowKey = WindowKey::new(u64::MAX);

/// A hidden helper window of `size`, owned by `owner` if given.
#[track_caller]
pub(crate) fn helper_window(
    event_loop: &RunnerEventLoop,
    size: PhysicalSize<u32>,
    owner: Option<&NativeWindow>,
    surface: SurfaceRequirements,
) -> NativeWindow {
    let definition = WindowDefinition::new(HELPER_WINDOW, "")
        .surface_size(size)
        .show_in_taskbar(owner.is_none());

    event_loop
        .create_window(&WindowSpec {
            definition: &definition,
            owner,
            transparent: false,
            surface,
        })
        .expect("the desktop creates helper windows")
}

/// Run `test` once inside an event loop on this thread, as soon as windows
/// can be created, then end the loop. Panics in `test` fail the caller; a
/// loop that ends without running `test` fails it too.
#[track_caller]
pub(crate) fn with_event_loop(test: impl FnOnce(&RunnerEventLoop) + 'static) {
    type Test = Box<dyn FnOnce(&RunnerEventLoop)>;

    struct Once {
        test: Option<Test>,
        ran: Rc<Cell<bool>>,
    }

    impl EventHandler for Once {
        fn resumed(&mut self, _: &RunnerEventLoop) {}

        fn surfaces_ready(&mut self, event_loop: &RunnerEventLoop) {
            if let Some(test) = self.test.take() {
                test(event_loop);
                self.ran.set(true);
            }

            event_loop.exit();
        }

        fn surfaces_lost(&mut self) {}

        fn about_to_wait(&mut self, _: &RunnerEventLoop) {}

        fn window_event(&mut self, _: &RunnerEventLoop, _: WindowId, _: GuiWindowEvent) {}

        fn wake(&mut self, _: &RunnerEventLoop) {}

        fn key_binding(&mut self, _: &RunnerEventLoop, _: WindowId, _: &str) {}
    }

    let ran = Rc::new(Cell::new(false));
    let handler = Once {
        test: Some(Box::new(test)),
        ran: ran.clone(),
    };

    backend::run_on_test_thread(|_| Ok(handler)).expect("the desktop runs an event loop");
    assert!(ran.get(), "the event loop ended before running the test");
}
