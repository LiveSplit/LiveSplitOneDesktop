//! Validated application document loading, independent of windows and preferences.
//!
//! Readers own file decoding and content invariants, not activation, confirmation
//! workflows or persistence. Callers publish a returned layout only after success.

use crate::localization::{Label, resolve};
use livesplit_core::{
    Lang, Layout, Run,
    layout::{self, LayoutSettings},
    run::parser::{TimerKind, composite},
};
use std::{
    cell::RefCell,
    error::Error,
    fs,
    io::{self, Cursor},
    path::{Path, PathBuf},
    rc::Rc,
    vec::IntoIter,
};

#[cfg(test)]
mod tests;

pub type Result<T> = std::result::Result<T, Box<dyn Error>>;

// Layout extensions are registered document identities. Other files use core's
// composite splits parser, retaining support for imported timer formats rather
// than restricting external opens to the native splits extension.
const LAYOUT_EXTENSIONS: &[&str] = &["lsl", "ls1l"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Splits,
    Layout,
}

impl Kind {
    pub fn for_path(path: &Path) -> Self {
        if path
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| {
                LAYOUT_EXTENSIONS
                    .iter()
                    .any(|known| extension.eq_ignore_ascii_case(known))
            })
        {
            Self::Layout
        } else {
            Self::Splits
        }
    }

    pub fn error_title(self) -> Label {
        match self {
            Self::Splits => Label::OpenSplitsFailedTitle,
            Self::Layout => Label::OpenLayoutFailedTitle,
        }
    }
}

/// A parsed, non-empty run and its source identity. Private fields prevent
/// callers from substituting unvalidated content while a confirmation is open.
pub struct RunFile {
    run: Run,
    path: PathBuf,
    native: bool,
}

impl RunFile {
    pub fn read(path: PathBuf, lang: Lang) -> Result<Self> {
        let bytes = fs::read(&path)?;
        let parsed = composite::parse(&bytes, Some(&path))?;

        if parsed.run.is_empty() {
            return Err(io::Error::other(resolve(Label::EmptySplitsError, lang)).into());
        }

        Ok(Self {
            run: parsed.run,
            path,
            native: parsed.kind == TimerKind::LiveSplit,
        })
    }

    /// Consume the validated content, source path and direct-save permission.
    pub fn into_parts(self) -> (Run, PathBuf, bool) {
        (self.run, self.path, self.native)
    }
}

/// A validated layout and source identity; decoding shares the startup reader.
pub struct LayoutFile {
    layout: Layout,
    path: PathBuf,
    native: bool,
}

impl LayoutFile {
    pub fn read(path: PathBuf) -> Result<Self> {
        let (layout, native) = read_layout(&path)?;
        Ok(Self {
            layout,
            path,
            native,
        })
    }

    /// Consume the validated content, source path and direct-save permission.
    pub fn into_parts(self) -> (Layout, PathBuf, bool) {
        (self.layout, self.path, self.native)
    }
}

/// An immutable file snapshot validated before asking to replace current data.
/// Confirmation continuations use these bytes' parsed content, without rereading
/// a file that may have changed or disappeared while the question was open,
/// unless the workflow's own save wrote that file (see
/// [`OpenRequest::reread_saved`]).
pub enum Prepared {
    Splits(RunFile),
    Layout(LayoutFile),
}

impl Prepared {
    /// Read a file as the kind its extension names.
    pub fn read(path: PathBuf, lang: Lang) -> Result<Self> {
        Self::read_as(Kind::for_path(&path), path, lang)
    }

    /// Read a file as `kind` whatever its extension, for files whose kind is
    /// already known, such as those the configuration's histories list.
    pub fn read_as(kind: Kind, path: PathBuf, lang: Lang) -> Result<Self> {
        match kind {
            Kind::Splits => RunFile::read(path, lang).map(Self::Splits),
            Kind::Layout => LayoutFile::read(path).map(Self::Layout),
        }
    }

    pub fn kind(&self) -> Kind {
        match self {
            Self::Splits(_) => Kind::Splits,
            Self::Layout(_) => Kind::Layout,
        }
    }

    pub fn path(&self) -> &Path {
        match self {
            Self::Splits(file) => &file.path,
            Self::Layout(file) => &file.path,
        }
    }
}

/// One continuation's validated document and the unprocessed part of its batch.
/// Advance the batch only after successful activation; dropping it on failure
/// or cancellation discards this request's remaining paths.
pub struct ReadyOpen {
    pub document: Prepared,
    pub remaining_files: IntoIter<PathBuf>,
}

/// Alternative dialog responses share one UI-thread delivery. The parsed run or
/// layout is never cloned per button, and can be activated only once. This handle
/// owns no application state, so dropping a cancelled question releases the batch
/// without a callback or a reference cycle.
#[derive(Clone)]
pub struct OpenRequest(Rc<RefCell<Option<ReadyOpen>>>);

impl OpenRequest {
    pub fn new(document: Prepared, remaining_files: IntoIter<PathBuf>) -> Self {
        Self(Rc::new(RefCell::new(Some(ReadyOpen {
            document,
            remaining_files,
        }))))
    }

    /// Release the borrow before applying the returned file or opening dialogs.
    /// A stale alternative response after activation returns `None`.
    pub fn take(&self) -> Option<ReadyOpen> {
        self.0.borrow_mut().take()
    }

    /// Read the document again if it is `kind`'s file at `path`, which the
    /// workflow waiting to open it just saved.
    ///
    /// Opening the current file with unsaved changes asks whether to save
    /// them first. Saving writes the file this request read before asking,
    /// so its snapshot is older than what the user chose to keep, and opening
    /// it would silently undo the save. Any other file keeps its snapshot.
    pub fn reread_saved(&self, kind: Kind, path: &Path, lang: Lang) -> Result<()> {
        let mut ready = self.0.borrow_mut();
        let Some(ready) = ready.as_mut() else {
            return Ok(());
        };

        if ready.document.kind() == kind && ready.document.path() == path {
            ready.document = Prepared::read_as(kind, path.to_owned(), lang)?;
        }

        Ok(())
    }
}

/// Read a non-empty JSON or XML layout and whether its format supports direct
/// saving. Reject unusable content before callers publish a path or save access.
pub fn read_layout(path: &Path) -> Result<(Layout, bool)> {
    let file = fs::read_to_string(path)?;

    if let Ok(settings) = LayoutSettings::from_json(Cursor::new(&file)) {
        // The XML parser already rejects component-free layouts, while JSON
        // settings parsing only checks the format. Enforce the same content
        // invariant before publishing a layout that its editor cannot open.
        if settings.components.is_empty() {
            return Err(layout::parser::Error::Empty.into());
        }

        return Ok((Layout::from_settings(settings), true));
    }

    layout::parser::parse(&file)
        .map(|layout| (layout, false))
        .map_err(Into::into)
}
