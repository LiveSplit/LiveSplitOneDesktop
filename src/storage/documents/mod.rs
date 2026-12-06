//! Reads, validates and writes application documents independently of windows
//! and preferences. Pending opens retain their parsed content and file identity.
//! Callers confirm replacements and publish file paths after activation succeeds.
//!
//! Failures are returned as [`OpenError`], [`SaveError`] and [`EmptyRun`], and
//! carry no user-facing text: callers localize the application's own failures
//! when they show them, and show technical causes verbatim.

use crate::{
    localization::{Label, resolve},
    storage::replacement::{Contents, Overwrite, Replacement, Source},
};
use livesplit_core::{
    Lang, Layout, Run, Segment, SharedTimer, Timer, TimerPhase,
    layout::{self, LayoutSettings},
    run::{
        LinkedLayout,
        parser::{TimerKind, composite},
        saver::livesplit,
    },
};
use livesplit_gui::diagnostics;
use std::{
    cell::RefCell,
    error::Error,
    fmt, fs,
    io::{self, Cursor, Read, Write},
    path::{self, Path, PathBuf},
    rc::Rc,
    str::Utf8Error,
    vec::IntoIter,
};

mod auto_splitter_data;
#[cfg(test)]
mod tests;

pub use auto_splitter_data::AutoSplitterData;

/// A run without segments, which the timer cannot hold. Its display text is a
/// diagnostic; the application shows its own localized message instead.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EmptyRun;

impl fmt::Display for EmptyRun {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the splits do not contain any segments")
    }
}

impl Error for EmptyRun {}

/// Why a document could not be read, or a pending open could not be refreshed
/// from a save.
#[derive(Debug)]
pub enum OpenError {
    Io(io::Error),
    /// Layouts are text; their bytes must be UTF-8.
    Encoding(Utf8Error),
    Splits(composite::Error),
    Layout(layout::parser::Error),
    EmptyRun,
    /// A save replaced the pending file with the other document kind.
    SavedAsDifferentType,
}

impl fmt::Display for OpenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => error.fmt(f),
            Self::Encoding(error) => error.fmt(f),
            Self::Splits(error) => error.fmt(f),
            Self::Layout(error) => error.fmt(f),
            Self::EmptyRun => EmptyRun.fmt(f),
            Self::SavedAsDifferentType => {
                f.write_str("the file was just saved as a different document type")
            }
        }
    }
}

impl Error for OpenError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Encoding(error) => Some(error),
            Self::Splits(error) => Some(error),
            Self::Layout(error) => Some(error),
            Self::EmptyRun | Self::SavedAsDifferentType => None,
        }
    }
}

impl From<io::Error> for OpenError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<Utf8Error> for OpenError {
    fn from(error: Utf8Error) -> Self {
        Self::Encoding(error)
    }
}

impl From<composite::Error> for OpenError {
    fn from(error: composite::Error) -> Self {
        Self::Splits(error)
    }
}

impl From<layout::parser::Error> for OpenError {
    fn from(error: layout::parser::Error) -> Self {
        Self::Layout(error)
    }
}

impl From<EmptyRun> for OpenError {
    fn from(EmptyRun: EmptyRun) -> Self {
        Self::EmptyRun
    }
}

/// Why a document could not be written. Every cause is technical and shown
/// verbatim.
#[derive(Debug)]
pub enum SaveError {
    Io(io::Error),
    /// Serializing splits writes into a string, which reports no details.
    Splits(fmt::Error),
    Layout(serde_json::Error),
}

impl fmt::Display for SaveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => error.fmt(f),
            Self::Splits(error) => error.fmt(f),
            Self::Layout(error) => error.fmt(f),
        }
    }
}

impl Error for SaveError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Splits(error) => Some(error),
            Self::Layout(error) => Some(error),
        }
    }
}

impl From<io::Error> for SaveError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<fmt::Error> for SaveError {
    fn from(error: fmt::Error) -> Self {
        Self::Splits(error)
    }
}

impl From<serde_json::Error> for SaveError {
    fn from(error: serde_json::Error) -> Self {
        Self::Layout(error)
    }
}

/// Layouts recognized by external opens and offered by the layout chooser.
/// Other files go through core's composite splits parser on external open.
pub const LAYOUT_EXTENSIONS: &[&str] = &["lsl", Kind::Layout.native_extension()];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Splits,
    Layout,
}

impl Kind {
    /// Filename extension of the format this application writes.
    pub const fn native_extension(self) -> &'static str {
        match self {
            Self::Splits => "lss",
            Self::Layout => "ls1l",
        }
    }

    /// Suggest an unused native filename beside an imported document. When
    /// that name is taken, the chooser opens the folder with no name selected.
    /// The chooser still owns the final selection and overwrite confirmation.
    pub fn import_save_location(self, source: &Path) -> Option<PathBuf> {
        // A bare relative source was read in the working directory. Native
        // choosers may start elsewhere unless they receive that directory.
        let source = path::absolute(source)
            .inspect_err(|error| {
                diagnostics::report(format_args!(
                    "Cannot locate the import directory for {}: {error}",
                    source.display()
                ))
            })
            .ok()?;
        let folder = source.parent().filter(|folder| folder.is_dir())?;
        let extension = self.native_extension();
        if !source
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case(extension))
        {
            let candidate = source.with_extension(extension);
            // Even a dangling symlink occupies the suggested name. This check
            // is just a dialog hint and never authorizes a write.
            match fs::symlink_metadata(&candidate) {
                Err(error) if error.kind() == io::ErrorKind::NotFound => return Some(candidate),
                Err(error) => diagnostics::report(format_args!(
                    "Cannot check the suggested save path {}: {error}",
                    candidate.display()
                )),
                Ok(_) => {}
            }
        }
        Some(folder.to_owned())
    }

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
}

/// A parsed, non-empty run and its source identity. Private fields prevent
/// callers from substituting unvalidated content while a confirmation is open.
pub struct RunFile {
    run: Run,
    linked_layout: Option<LayoutReplacement>,
    path: PathBuf,
    native: bool,
    source: Source,
}

impl RunFile {
    pub fn read(path: PathBuf) -> Result<Self, OpenError> {
        let (source, mut file) = Source::open(&path)?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        let (run, native) = parse_run(&bytes, &path)?;

        Ok(Self {
            linked_layout: LayoutReplacement::prepare(&run),
            run,
            path,
            native,
            source,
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
    source: Source,
}

impl LayoutFile {
    pub fn read(path: PathBuf) -> Result<Self, OpenError> {
        let (source, mut file) = Source::open(&path)?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        let (layout, native) = parse_layout(&bytes)?;
        Ok(Self {
            layout,
            path,
            native,
            source,
        })
    }

    fn replace_snapshot(&mut self, bytes: &[u8], source: Source) -> Result<(), OpenError> {
        (self.layout, self.native) = parse_layout(bytes)?;
        self.source = source;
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
    pub fn read(path: PathBuf) -> Result<Self, OpenError> {
        Self::read_as(Kind::for_path(&path), path)
    }

    /// Read a file as `kind` whatever its extension, for files whose kind is
    /// already known, such as those the configuration's histories list.
    pub fn read_as(kind: Kind, path: PathBuf) -> Result<Self, OpenError> {
        match kind {
            Kind::Splits => RunFile::read(path).map(Self::Splits),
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

    fn source(&self) -> &Source {
        match self {
            Self::Splits(file) => &file.source,
            Self::Layout(file) => &file.source,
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

/// The authorized attempt and the live timer that must acknowledge this write.
/// A stale timing choice must be rejected before creating or replacing a file.
pub struct SplitsSnapshot<'a> {
    live: &'a SharedTimer,
    source: Timer,
    times: AttemptTimes,
}

/// An owned save path and the kind of write the chooser authorized.
pub struct SaveDestination {
    pub path: PathBuf,
    pub overwrite: Overwrite,
}

impl From<PathBuf> for SaveDestination {
    fn from(path: PathBuf) -> Self {
        Self {
            path,
            overwrite: Overwrite::Allow,
        }
    }
}

impl<'a> SplitsSnapshot<'a> {
    /// The command sink captured this timer between the reset and the next
    /// start, so serialization cannot accidentally include a later attempt.
    pub fn after_reset(live: &'a SharedTimer, source: Timer) -> Self {
        Self {
            live,
            source,
            times: AttemptTimes::Include,
        }
    }

    /// A save-before-replacement can acknowledge only the metadata in the
    /// source it serialized. Reading it from the live timer after I/O would
    /// also acknowledge changes made during or immediately after the write.
    pub fn auto_splitter_data(&self) -> AutoSplitterData {
        AutoSplitterData::capture(self.source.run())
    }

    /// Select the timing policy and copy the timer under one read lock. A
    /// rejected decision costs no run clone and has no persistence effects.
    /// The selector must use the supplied timer view without reacquiring its lock.
    pub fn capture(
        live: &'a SharedTimer,
        choose: impl FnOnce(&Timer) -> Option<AttemptTimes>,
    ) -> Option<Self> {
        let timer = live.read().expect("timer lock should not be poisoned");
        Some(Self {
            live,
            times: choose(&timer)?,
            source: timer.clone(),
        })
    }

    /// Write a single snapshot and file its history before acknowledging the
    /// save. The UI thread owns document replacement and serializes saves.
    /// Hotkeys and auto splitters can still mutate the shared timer throughout
    /// serialization, file replacement and preference persistence.
    pub fn save(
        self,
        destination: impl Into<SaveDestination>,
        record: impl FnOnce(PathBuf, &Timer),
    ) -> Result<Saved, SaveError> {
        let SaveDestination { path, overwrite } = destination.into();
        self.persist_snapshot(|source, bytes| {
            let saved = Saved::write(Kind::Splits, &path, bytes, overwrite)?;
            record(path, source);
            Ok(saved)
        })
    }

    fn persist_snapshot(
        self,
        persist: impl FnOnce(&Timer, Vec<u8>) -> Result<Saved, SaveError>,
    ) -> Result<Saved, SaveError> {
        let Self {
            live,
            mut source,
            times,
        } = self;
        let mut xml = String::new();
        let discard_active =
            times == AttemptTimes::Discard && source.current_phase() != TimerPhase::NotRunning;
        if discard_active {
            livesplit::save_run(&source.clone().into_run(false), &mut xml)?;
        } else {
            livesplit::save_timer(&source, &mut xml)?;
        }

        let mut saved = persist(&source, xml.into_bytes())?;
        let mut live = live.write().expect("timer lock should not be poisoned");

        saved.newer_splits = !same_splits(&mut source, &live);

        // A later layout question can still cancel the reset. A deliberately
        // excluded attempt remains eligible for a future save even when no
        // command arrived during this write.
        if !saved.newer_splits && !discard_active {
            live.mark_as_unmodified();
        }
        Ok(saved)
    }
}

/// Compare save inputs under the same lock that acknowledges them. Only
/// explicit saves pay for the snapshot and comparison. Check the document
/// itself here because metadata can change without advancing the attempt.
fn same_splits(source: &mut Timer, live: &Timer) -> bool {
    // Skipping an empty segment can advance the cursor with identical run
    // data. The timing method selects the PB when finalizing an active run.
    if source.current_split_index() != live.current_split_index()
        || source.current_phase() != live.current_phase()
        || source.current_timing_method() != live.current_timing_method()
    {
        return false;
    }

    // A pause followed by a resume changes the pause time written to history
    // even when the final phase is the same. While still paused, compare the
    // frozen real time instead, as the duration of that pause keeps growing.
    let same_pauses = if live.current_phase() == TimerPhase::Paused {
        source.snapshot().current_time().real_time == live.snapshot().current_time().real_time
    } else {
        source.get_pause_time() == live.get_pause_time()
    };
    if !same_pauses {
        return false;
    }

    // Temporary display variables are omitted by the splits saver. Auto
    // splitters may update or add them every tick. Align only those values
    // in our private copy so they cannot indefinitely delay save-before-quit.
    for (name, variable) in live.run().metadata().custom_variables() {
        if !variable.is_permanent
            && source.run().metadata().custom_variable_value(name) != Some(variable.value.as_str())
        {
            source.set_custom_variable(name, variable.value.as_str());
        }
    }

    source.run() == live.run()
}

/// A completed save retains its exact serialized bytes and the identity of
/// the replaced directory entry for workflows waiting to open that document.
pub struct Saved {
    kind: Kind,
    bytes: Vec<u8>,
    replacement: Replacement,
    // Sampled after both the document and its preferences were written. A
    // destructive continuation must ask about newer edits before proceeding.
    newer_splits: bool,
}

impl Saved {
    /// Serialize the displayed layout in the native format. Retain the bytes
    /// used for replacement so a pending open can adopt this exact revision.
    pub fn write_layout(
        path: &Path,
        settings: &LayoutSettings,
        overwrite: Overwrite,
    ) -> Result<Self, SaveError> {
        let mut bytes = Vec::new();
        settings.write_json(&mut bytes)?;
        Self::write(Kind::Layout, path, bytes, overwrite)
    }

    pub fn write(
        kind: Kind,
        path: &Path,
        bytes: Vec<u8>,
        overwrite: Overwrite,
    ) -> Result<Self, SaveError> {
        let replacement =
            overwrite.write(path, Contents::Document, |file| file.write_all(&bytes))?;
        Ok(Self {
            kind,
            bytes,
            replacement,
            newer_splits: false,
        })
    }

    /// Whether this splits write finished with newer live changes. Replacing
    /// the run or quitting requires another confirmation in that case.
    pub fn has_newer_splits(&self) -> bool {
        self.newer_splits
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
    /// Symbolic links resolve to their target. An independent hard-linked
    /// entry retains the old file. Content is always taken from the save
    /// receipt, even if another process has since rewritten the destination.
    pub fn refresh_saved(&self, saved: &Saved) -> Result<(), OpenError> {
        let mut ready = self.0.borrow_mut();
        let Some(ready) = ready.as_mut() else {
            return Ok(());
        };

        if let Some(source) = saved.replacement.successor(ready.document.source())? {
            // Save As can overwrite the pending file with the other document
            // type. Activating its old contents would reset the live timer and
            // give the stale document direct-save access to the new file.
            if ready.document.kind() != saved.kind {
                return Err(OpenError::SavedAsDifferentType);
            }

            match &mut ready.document {
                Prepared::Splits(file) => {
                    let (run, native) = parse_run(&saved.bytes, &file.path)?;
                    if file.run.linked_layout() != run.linked_layout() {
                        file.linked_layout = LayoutReplacement::prepare(&run);
                    }
                    file.source = source;
                    file.run = run;
                    file.native = native;
                }
                Prepared::Layout(file) => file.replace_snapshot(&saved.bytes, source)?,
            }
        } else if let Prepared::Splits(file) = &mut ready.document
            && let Some(LayoutReplacement::File(layout)) = &mut file.linked_layout
            && let Some(source) = saved.replacement.successor(&layout.source)?
        {
            match saved.kind {
                Kind::Layout => layout.replace_snapshot(&saved.bytes, source)?,
                Kind::Splits => {
                    // An unusable optional link keeps the current layout, just
                    // as it would if these splits were opened after the save.
                    diagnostics::report(format_args!(
                        "Linked layout {} was replaced with splits; retaining the current layout",
                        layout.path.display()
                    ));
                    file.linked_layout = None;
                }
            }
        }
        Ok(())
    }
}

/// Read a non-empty JSON or XML layout and whether its format supports direct
/// saving. Reject unusable content before callers publish a path or save access.
pub fn read_layout(path: &Path) -> Result<(Layout, bool), OpenError> {
    parse_layout(&fs::read(path)?)
}

/// Construct a single-segment run that the timer can start, using the caller's
/// resolved language for the initial segment name.
pub fn default_run(lang: Lang) -> Run {
    let mut run = Run::new();
    run.push_segment(Segment::new(resolve(Label::Time, lang)));
    run
}

/// Install an edited or opened run. An empty replacement leaves the timer
/// untouched. File history belongs to the caller that opened or saved a file.
pub fn replace_run(timer: &mut Timer, run: Run) -> Result<(), EmptyRun> {
    timer.set_run(run).map_err(|_| EmptyRun)
}

/// Read a non-empty run and whether its format supports direct saves. Startup
/// resolves linked layouts separately. A comparison import only needs the run.
pub fn read_run(path: &Path) -> Result<(Run, bool), OpenError> {
    parse_run(&fs::read(path)?, path)
}

/// Disk reads and the workflow's serialized snapshot obey the same validation;
/// changing either path alone must not admit a run the timer cannot activate.
fn parse_run(bytes: &[u8], path: &Path) -> Result<(Run, bool), OpenError> {
    let parsed = composite::parse(bytes, Some(path))?;
    if parsed.run.is_empty() {
        return Err(OpenError::EmptyRun);
    }
    Ok((parsed.run, parsed.kind == TimerKind::LiveSplit))
}

fn parse_layout(bytes: &[u8]) -> Result<(Layout, bool), OpenError> {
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
