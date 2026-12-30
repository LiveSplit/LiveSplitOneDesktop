//! File choosers that run a nested event loop on the UI thread, as the
//! Windows and AppKit choosers do.
//!
//! The call returns once the user answered, and the nested loop keeps the
//! application's windows responding meanwhile. rfd's synchronous API shows
//! them; the answer is still handed over through a background task, so
//! callers handle every platform the same way.
//!
//! The chooser has no owner window, as when the application showed it
//! itself. Owning it would change where the platforms place it and which
//! window they disable, and the runner's input block already keeps the
//! application's windows from reacting while it is open.

use crate::{
    BackgroundExecutor, BackgroundTask,
    host::file_chooser::{FileChoice, FileChooser, Mode},
    platform::backend::NativeWindow,
};
use rfd::FileDialog;

pub(crate) fn show(
    chooser: FileChooser,
    _owner: Option<&NativeWindow>,
    executor: &BackgroundExecutor,
) -> BackgroundTask<FileChoice> {
    let choice = choose(chooser, FileDialog::new());
    executor.spawn(async move { choice })
}

/// macOS may attach a sheet to an overlay owner so AppKit keeps the picker
/// on that owner's fullscreen Space. Windows retains its unowned chooser.
#[cfg(target_os = "macos")]
pub(crate) fn show_owned(
    chooser: FileChooser,
    owner: &NativeWindow,
    executor: &BackgroundExecutor,
) -> BackgroundTask<FileChoice> {
    let choice = choose(
        chooser,
        FileDialog::new().set_parent(owner.winit().as_ref()),
    );
    executor.spawn(async move { choice })
}

fn choose(chooser: FileChooser, dialog: FileDialog) -> FileChoice {
    let mut dialog = dialog.set_title(chooser.title);

    for filter in &chooser.filters {
        dialog = dialog.add_filter(&filter.name, &filter.extensions);
    }

    if let Some(directory) = chooser.directory {
        dialog = dialog.set_directory(directory);
    }

    if let Some(file_name) = chooser.file_name {
        dialog = dialog.set_file_name(file_name);
    }

    // Only AppKit's save panel shows it; rfd ignores it elsewhere.
    if let Some(format_label) = chooser.format_label {
        dialog = dialog.set_format_label(format_label);
    }

    // rfd reports neither its own failures nor the system's: both end like a
    // cancellation, which is all these platforms' choosers can tell apart.
    let path = match chooser.mode {
        Mode::Open => dialog.pick_file(),
        Mode::Save => dialog.save_file(),
    };

    path.map_or(FileChoice::Cancelled, FileChoice::Selected)
}
