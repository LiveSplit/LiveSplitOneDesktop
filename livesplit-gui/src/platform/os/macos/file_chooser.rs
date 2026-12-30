//! AppKit picker placement for fullscreen overlay families. NativeModalHost
//! still owns modality and level restoration; borrowed owners stay alive for
//! the synchronous panel loop. Ordinary desktop pickers retain their placement.

use crate::{
    BackgroundExecutor, BackgroundTask,
    host::file_chooser::{FileChoice, FileChooser},
    platform::{backend::NativeWindow, desktop::file_chooser::modal_loop},
};

pub(crate) fn show(
    chooser: FileChooser,
    owner: Option<&NativeWindow>,
    executor: &BackgroundExecutor,
) -> BackgroundTask<FileChoice> {
    if let Some(owner) = owner.filter(|owner| owner.fullscreen_auxiliary()) {
        modal_loop::show_owned(chooser, owner, executor)
    } else {
        modal_loop::show(chooser, owner, executor)
    }
}
