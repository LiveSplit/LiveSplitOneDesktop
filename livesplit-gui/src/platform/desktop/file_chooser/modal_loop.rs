//! File choosers that run a nested event loop on the UI thread, as the
//! Windows and AppKit choosers do.
//!
//! The call returns once the user answered, and the nested loop keeps the
//! application's windows responding meanwhile. rfd's synchronous API shows
//! them; the answer is still handed over through a background task, so
//! callers handle every platform the same way.
//!
//! Ordinary desktop and Windows choosers have no owner window. Owning a chooser
//! changes its placement and which window it disables, while the runner already
//! blocks application input during the dialog. On macOS, a window participating
//! in fullscreen owns its chooser as a sheet to keep it in the same Space.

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
    let dialog = FileDialog::new();
    #[cfg(target_os = "macos")]
    let dialog = if let Some(owner) = _owner.filter(|owner| owner.participates_in_fullscreen()) {
        dialog.set_parent(owner.winit().as_ref())
    } else {
        dialog
    };
    let choice = choose(chooser, dialog);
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
