//! Completes a bare save name using the filter selected in the portal. The
//! chooser owns overwrite confirmation and storage enforces create-only writes.

use crate::{
    host::file_chooser::{ChooserFailure, FailureReason, FileChoice, FileChooser, Mode},
    platform::desktop::portal::filters,
};
use std::{collections::HashMap, env, fs, io, path::PathBuf};
use zbus::zvariant::OwnedValue;

type PortalFilter = (String, Vec<(u32, String)>);

pub(crate) fn complete_name(
    chooser: &FileChooser,
    choice: FileChoice,
    results: &HashMap<String, OwnedValue>,
) -> Result<FileChoice, ChooserFailure> {
    let FileChoice::Selected(path) = &choice else {
        return Ok(choice);
    };
    if chooser.mode != Mode::Save || path.file_name().is_none() || path.extension().is_some() {
        return Ok(choice);
    }

    // Match an offered filter rather than deriving a suffix from an arbitrary
    // portal glob. Without a returned filter, multiple choices are ambiguous:
    // the user may have explicitly selected All Files.
    let filter = match results.get("current_filter") {
        Some(value) => {
            let selected = value
                .try_clone()
                .and_then(PortalFilter::try_from)
                .map_err(|e| ChooserFailure::new(FailureReason::Interrupted, e))?;
            filters(chooser)
                .iter()
                .position(|filter| *filter == selected)
                .map(|index| &chooser.filters[index])
        }
        None => match chooser.filters.as_slice() {
            [only] => Some(only),
            _ => None,
        },
    };
    if let Some(filter) = filter
        && let [extension] = filter.extensions.as_slice()
        && extension != "*"
        && !extension.is_empty()
    {
        Ok(FileChoice::CreateNew(path.with_added_extension(extension)))
    } else {
        Ok(choice)
    }
}

pub(crate) async fn needs_confirmation(path: PathBuf) -> Result<bool, ChooserFailure> {
    // A document-portal export grants access to one filename. Ask the portal
    // for the corrected name, even if no sibling is visible in the export.
    if env::var_os("XDG_RUNTIME_DIR")
        .is_some_and(|dir| path.starts_with(PathBuf::from(dir).join("doc")))
    {
        return Ok(true);
    }

    // The path may be on a network mount. Check on the blocking pool and
    // count even a dangling link as an occupied name. A later race is caught
    // when the application atomically publishes a create-only selection.
    tokio::task::spawn_blocking(move || match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(ChooserFailure::new(FailureReason::Interrupted, e)),
    })
    .await
    .map_err(|e| ChooserFailure::new(FailureReason::Interrupted, e))?
}
