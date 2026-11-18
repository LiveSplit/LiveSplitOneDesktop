//! Reads, validates and writes application documents independently of windows
//! and preferences. Pending opens retain their parsed content and file identity.
//! Callers own confirmation and activation, and publish documents after success.

use crate::localization::{Label, resolve};
use livesplit_core::{
    Lang, Layout, Run, Timer, TimerPhase,
    layout::{self, LayoutSettings},
    run::{
        LinkedLayout,
        parser::{TimerKind, composite},
        saver::livesplit,
    },
};
use livesplit_gui::diagnostics;
use same_file::Handle;
use std::{
    cell::RefCell,
    error::Error,
    fs,
    io::{self, Cursor, Read, Write},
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
    linked_layout: Option<LayoutReplacement>,
    path: PathBuf,
    native: bool,
    identity: Handle,
}

impl RunFile {
    pub fn read(path: PathBuf, lang: Lang) -> Result<Self> {
        let mut identity = Handle::from_file(fs::File::open(&path)?)?;
        let mut bytes = Vec::new();
        identity.as_file_mut().read_to_end(&mut bytes)?;
        let (run, native) = parse_run(&bytes, &path, lang)?;

        Ok(Self {
            linked_layout: LayoutReplacement::prepare(&run),
            run,
            path,
            native,
            identity,
        })
    }

    /// Consume the validated content, source path and direct-save permission.
    pub fn into_parts(self) -> (Run, PathBuf, bool, Option<LayoutReplacement>) {
        (self.run, self.path, self.native, self.linked_layout)
    }
}

/// The layout an incoming run can actually install. A missing or unreadable
/// link keeps the current layout and therefore requires no save question.
pub enum LayoutReplacement {
    Default,
    File(Box<LayoutFile>),
}

impl LayoutReplacement {
    fn prepare(run: &Run) -> Option<Self> {
        match run.linked_layout()? {
            LinkedLayout::Default => Some(Self::Default),
            LinkedLayout::Path(path) => match LayoutFile::read(path.into()) {
                Ok(file) => Some(Self::File(Box::new(file))),
                Err(error) => {
                    diagnostics::report(format_args!(
                        "Cannot open linked layout {path}: {error}; retaining the current layout"
                    ));
                    None
                }
            },
        }
    }
}

/// A validated layout and source identity; decoding shares the startup reader.
pub struct LayoutFile {
    layout: Layout,
    path: PathBuf,
    native: bool,
    identity: Handle,
}

impl LayoutFile {
    pub fn read(path: PathBuf) -> Result<Self> {
        let mut identity = Handle::from_file(fs::File::open(&path)?)?;
        let mut bytes = Vec::new();
        identity.as_file_mut().read_to_end(&mut bytes)?;
        let (layout, native) = parse_layout(&bytes)?;
        Ok(Self {
            layout,
            path,
            native,
            identity,
        })
    }

    fn refresh_saved(&mut self, saved: &Saved) -> Result<()> {
        if saved.kind == Kind::Layout && self.identity == saved.identity {
            (self.layout, self.native) = parse_layout(&saved.bytes)?;
        }
        Ok(())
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
/// [`OpenRequest::refresh_saved`]).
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

/// Which attempt data a splits save includes. Ordinary saves include a running
/// attempt. A save-before-reset must honor the answer to Update Times while
/// leaving the live attempt available if a later confirmation is cancelled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttemptTimes {
    Include,
    Discard,
}

impl AttemptTimes {
    pub fn save(self, timer: &mut Timer, path: &Path) -> Result<Saved> {
        let mut xml = String::new();
        let discard_active =
            self == Self::Discard && timer.current_phase() != TimerPhase::NotRunning;
        if discard_active {
            livesplit::save_run(&timer.clone().into_run(false), &mut xml)?;
        } else {
            livesplit::save_timer(timer, &mut xml)?;
        }

        let saved = Saved::write(Kind::Splits, path, xml.into_bytes())?;
        // A later layout prompt can still cancel the reset. Keep the live
        // attempt eligible for a save if the runner then chooses to keep it.
        if !discard_active {
            timer.mark_as_unmodified();
        }

        Ok(saved)
    }
}

/// A successful write's exact serialized bytes and filesystem identity.
/// The handle keeps identity stable through renames and subsequent writes;
/// callers forward this outcome explicitly to a waiting open continuation.
pub struct Saved {
    kind: Kind,
    bytes: Vec<u8>,
    identity: Handle,
}

impl Saved {
    /// Write the serialized document and retain the bytes and identity of that
    /// exact write. As with a normal filesystem write, an I/O error can leave
    /// a partially modified destination; callers must not mark that save clean.
    pub fn write(kind: Kind, path: &Path, bytes: Vec<u8>) -> Result<Self> {
        let mut file = fs::File::create(path)?;
        file.write_all(&bytes)?;
        Ok(Self {
            kind,
            bytes,
            identity: Handle::from_file(file)?,
        })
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

    /// Check at the layout confirmation boundary. Saving the splits waiting to
    /// be reopened may itself have changed their link.
    pub fn replaces_linked_layout(&self) -> bool {
        self.0.borrow().as_ref().is_some_and(|ready| {
            matches!(
                &ready.document, Prepared::Splits(file) if file.linked_layout.is_some()
            )
        })
    }

    /// Refresh a matching document from the workflow's exact saved bytes.
    ///
    /// Opening the current file with unsaved changes asks whether to save
    /// them first. Saving writes the file this request read before asking,
    /// so its snapshot is older than what the user chose to keep, and opening
    /// it would silently undo the save. Any other file keeps its snapshot.
    /// Filesystem identity handles case aliases and links without imposing a
    /// platform-wide case rule on volumes that can have different semantics.
    /// No disk read occurs after saving, so a watcher replacing the file cannot
    /// substitute its content for what this workflow chose to preserve.
    pub fn refresh_saved(&self, saved: &Saved, lang: Lang) -> Result<()> {
        let mut ready = self.0.borrow_mut();
        let Some(ready) = ready.as_mut() else {
            return Ok(());
        };

        match &mut ready.document {
            Prepared::Splits(file) => {
                if saved.kind == Kind::Splits && file.identity == saved.identity {
                    let (run, native) = parse_run(&saved.bytes, &file.path, lang)?;
                    if file.run.linked_layout() != run.linked_layout() {
                        file.linked_layout = LayoutReplacement::prepare(&run);
                    }
                    file.run = run;
                    file.native = native;
                } else if let Some(LayoutReplacement::File(layout)) = &mut file.linked_layout {
                    layout.refresh_saved(saved)?;
                }
            }
            Prepared::Layout(file) => file.refresh_saved(saved)?,
        }
        Ok(())
    }
}

/// Read a non-empty JSON or XML layout and whether its format supports direct
/// saving. Reject unusable content before callers publish a path or save access.
pub fn read_layout(path: &Path) -> Result<(Layout, bool)> {
    parse_layout(&fs::read(path)?)
}

/// Disk reads and the workflow's serialized snapshot obey the same validation;
/// changing either path alone must not admit a run the timer cannot activate.
fn parse_run(bytes: &[u8], path: &Path, lang: Lang) -> Result<(Run, bool)> {
    let parsed = composite::parse(bytes, Some(path))?;
    if parsed.run.is_empty() {
        return Err(io::Error::other(resolve(Label::EmptySplitsError, lang)).into());
    }
    Ok((parsed.run, parsed.kind == TimerKind::LiveSplit))
}

fn parse_layout(bytes: &[u8]) -> Result<(Layout, bool)> {
    let file = std::str::from_utf8(bytes)?;

    if let Ok(settings) = LayoutSettings::from_json(Cursor::new(&file)) {
        // The XML parser already rejects component-free layouts, while JSON
        // settings parsing only checks the format. Enforce the same content
        // invariant before publishing a layout that its editor cannot open.
        if settings.components.is_empty() {
            return Err(layout::parser::Error::Empty.into());
        }

        return Ok((Layout::from_settings(settings), true));
    }

    layout::parser::parse(file)
        .map(|layout| (layout, false))
        .map_err(Into::into)
}
