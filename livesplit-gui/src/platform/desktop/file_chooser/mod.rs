//! Showing native file choosers, selected by how the platform's chooser runs.
//!
//! Every backend exposes `show(chooser, owner, executor)`, which returns a
//! background task that publishes the answer and wakes the event loop. The
//! runner's input block and the always-on-top handling belong to the caller,
//! `NativeModalHost`, not to these backends.

cfg_select! {
    target_os = "linux" => {
        mod portal;
        pub(crate) use portal::show;
    }
    _ => {
        mod modal_loop;
        pub(crate) use modal_loop::show;
    }
}
