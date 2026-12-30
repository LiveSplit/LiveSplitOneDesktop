//! Showing native file choosers, selected by how the platform's chooser runs.
//!
//! Every backend exposes `show(chooser, owner, executor)`, which returns a
//! background task that publishes the answer and wakes the event loop. The
//! runner's input block and the always-on-top handling belong to the caller,
//! `NativeModalHost`, not to these backends.

cfg_select! {
    target_os = "linux" => {
        pub(crate) use crate::platform::desktop::portal::show;
    }
    target_os = "macos" => {
        pub(crate) mod modal_loop;
        pub(crate) use crate::platform::os::macos::file_chooser::show;
    }
    _ => {
        mod modal_loop;
        pub(crate) use modal_loop::show;
    }
}

use crate::{
    BackgroundExecutor, WindowLevel,
    host::file_chooser::{FileChooser, ModalGuard, ModalState, PendingFile},
    platform::{
        backend::{NativeWindow, WeakNativeWindow},
        windowing::NativeWindowOps,
    },
};
use std::{cell::Cell, rc::Rc};

/// Shows native modals, such as file choosers, for a window, and can be kept
/// by content between events.
///
/// It holds no strong reference: once the runner removed the window, modals
/// open without an owner.
#[derive(Clone)]
pub struct NativeModalHost {
    window: WeakNativeWindow,
    /// The level the runner last applied, which a modal restores.
    level: Rc<Cell<WindowLevel>>,
    modal: ModalState,
}

impl NativeModalHost {
    pub(crate) fn new(
        window: &NativeWindow,
        level: Rc<Cell<WindowLevel>>,
        modal: ModalState,
    ) -> Self {
        Self {
            window: window.downgrade(),
            level,
            modal,
        }
    }

    /// Show a file chooser for this window. Its answer arrives through
    /// `executor`'s wake; drain it in `Application::on_background_work`.
    ///
    /// Until the returned handle is dropped, no window of the application
    /// receives input, and an always-on-top window is a normal one, so it
    /// covers neither the chooser nor other applications the user may switch
    /// to. Show one chooser at a time.
    pub fn choose_file(&self, chooser: FileChooser, executor: &BackgroundExecutor) -> PendingFile {
        let modal = self.modal_guard();
        let task = show(chooser, self.window.upgrade().as_ref(), executor);
        PendingFile::new(task, modal)
    }

    pub(crate) fn modal_guard(&self) -> ModalGuard {
        let owner = self.window.clone();
        ModalGuard::open(
            self.modal.clone(),
            self.level.clone(),
            Box::new(move |level| {
                if let Some(window) = owner.upgrade() {
                    window.set_window_level(level);
                }
            }),
        )
    }
}
