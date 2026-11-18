//! Windowless application-menu sections, controls and file commands.
//!
//! The model owns command identities, localized labels and availability, not
//! icons, native menu state or command effects. Callers supply an immutable
//! timer/run snapshot and a resolved language. Comparison, known-splits and
//! known-layout indices retain their existing selection-time meaning; refresh
//! native menu caches when state changes.

use crate::localization::{Label, resolve};
use livesplit_core::{Lang, TimingMethod, timing::TimerPhase};
use std::{
    cmp::Ordering,
    collections::{BTreeMap, HashMap, HashSet},
    ffi::OsStr,
    path::{Path, PathBuf},
};

#[cfg(test)]
pub mod tests;

/// Application actions shared by menu renderers, independent of native item IDs.
/// Comparison indices must be resolved against the current run at dispatch time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    EditSplits,
    AutoSplitter,
    NewSplits,
    OpenSplits,
    SaveSplits,
    SaveSplitsAs,
    EditLayout,
    NewLayout,
    OpenLayout,
    SaveLayout,
    SaveLayoutAs,
    StartTimer,
    Split,
    Reset,
    UndoSplit,
    SkipSplit,
    TogglePause,
    UndoAllPauses,
    Settings,
    About,
    Exit,
    SetComparison(usize),
    SetTimingMethod(TimingMethod),
    /// Open one of the snapshot's known splits files, by its index in
    /// [`State::known_splits`]. Like comparison indices, it must be resolved
    /// against the current configuration at dispatch time.
    OpenKnownSplits(usize),
    /// Open one of the snapshot's known layout files, by its index in
    /// [`State::known_layouts`], resolved like [`Command::OpenKnownSplits`].
    OpenKnownLayout(usize),
}

/// Borrowed, renderer-independent command metadata; resolving it allocates nothing.
/// File labels are relative to their Splits/Layout group. Comparison names are
/// authored content and remain unchanged by localization.
#[derive(Clone, Copy)]
pub struct Description<'a> {
    pub command: Command,
    pub label: &'a str,
    pub enabled: bool,
    pub selected: bool,
    pub disabled_reason: Option<&'static str>,
}

/// A splits file the configuration knows from opening or saving it, under the
/// game and category its run had then. The names are authored content and are
/// never localized.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KnownSplits {
    pub game: String,
    pub category: String,
    pub path: PathBuf,
}

/// One row of an Open submenu.
pub enum KnownRow {
    /// A known file, opened directly from this row: a layout, or the splits
    /// of a game with a single known file.
    File(KnownFile),
    /// A game with several known splits files, as a submenu of its categories.
    Categories { game: String, files: Vec<KnownFile> },
}

impl KnownRow {
    /// The row's text, which also orders the rows.
    pub fn title(&self) -> &str {
        match self {
            Self::File(file) => &file.label,
            Self::Categories { game, .. } => game,
        }
    }
}

/// A known splits or layout file as a menu item.
pub struct KnownFile {
    pub command: Command,
    pub label: String,
    /// Whether this is the file the timer has open.
    pub selected: bool,
}

/// Snapshot captured for menu opening, changed native publications or comparison
/// selection. Unchanged cache checks borrow live state without copying names.
/// Owned names release the timer read lock before localization or popup effects.
pub struct State {
    pub current_phase: TimerPhase,
    pub auto_splitter_active: bool,
    pub editing_splits: bool,
    pub editing_auto_splitter: bool,
    pub current_split_index: Option<usize>,
    pub segment_count: usize,
    pub current_comparison: String,
    pub comparisons: Vec<String>,
    pub current_timing_method: TimingMethod,
    pub splits_modified: bool,
    pub layout_modified: bool,
    /// Every known splits file, in the configuration's order (game, category,
    /// path). [`Command::OpenKnownSplits`] indexes this list.
    pub known_splits: Vec<KnownSplits>,
    /// The splits file the timer has open, which its known entry marks.
    pub current_splits_path: Option<PathBuf>,
    /// Every known layout file, in the configuration's order (by path).
    /// [`Command::OpenKnownLayout`] indexes this list.
    pub known_layouts: Vec<PathBuf>,
    /// The layout file the timer has open, which its known entry marks.
    pub current_layout_path: Option<PathBuf>,
}

/// Sections are separated by one divider; their order is independent of rendering.
#[derive(Clone, Copy)]
pub enum Section {
    Timer,
    Comparison,
    Files,
    Application,
    Exit,
}

impl Section {
    pub const ORDER: [Self; 5] = [
        Self::Timer,
        Self::Comparison,
        Self::Files,
        Self::Application,
        Self::Exit,
    ];
}

/// Pause and Resume share a command but have distinct presentation identities.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimerControl {
    Split,
    UndoSplit,
    Pause,
    Resume,
    Reset,
    SkipSplit,
    UndoAllPauses,
}

impl TimerControl {
    pub const fn action(self) -> Command {
        match self {
            Self::Split => Command::Split,
            Self::UndoSplit => Command::UndoSplit,
            Self::Pause | Self::Resume => Command::TogglePause,
            Self::Reset => Command::Reset,
            Self::SkipSplit => Command::SkipSplit,
            Self::UndoAllPauses => Command::UndoAllPauses,
        }
    }
}

#[derive(Clone, Copy)]
pub struct TimerButton {
    pub control: TimerControl,
    pub label: &'static str,
    pub enabled: bool,
}

/// An inactive run has a text action; active attempts use the six-button grid.
/// Keeping these alternatives explicit prevents presenting both at once.
pub enum TimerMenu {
    Start,
    Controls([TimerButton; 6]),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileTarget {
    Splits,
    Layout,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileOperation {
    Edit,
    New,
    Open,
    Save,
    SaveAs,
}

impl FileOperation {
    pub const ORDER: [Self; 5] = [Self::Edit, Self::New, Self::Open, Self::Save, Self::SaveAs];
}

/// Both file menus use the same operation order; only editing Splits is gated.
/// Dirty state decorates the submenu and does not disable any save operation.
pub struct FileMenuDescription {
    pub target: FileTarget,
    pub dirty: bool,
}

impl FileMenuDescription {
    pub fn command(&self, operation: FileOperation) -> Command {
        use FileOperation::{Edit, New, Open, Save, SaveAs};
        use FileTarget::{Layout, Splits};

        match (self.target, operation) {
            (Splits, Edit) => Command::EditSplits,
            (Splits, New) => Command::NewSplits,
            (Splits, Open) => Command::OpenSplits,
            (Splits, Save) => Command::SaveSplits,
            (Splits, SaveAs) => Command::SaveSplitsAs,
            (Layout, Edit) => Command::EditLayout,
            (Layout, New) => Command::NewLayout,
            (Layout, Open) => Command::OpenLayout,
            (Layout, Save) => Command::SaveLayout,
            (Layout, SaveAs) => Command::SaveLayoutAs,
        }
    }
}

impl State {
    /// Describe a command for this snapshot. A missing comparison returns `None`
    /// rather than inventing a label or mapping its index to another command.
    pub fn describe(&self, command: Command, lang: Lang) -> Option<Description<'_>> {
        if let Command::OpenKnownSplits(index) = command {
            // Menus title these rows by game and category (`known_games`),
            // which depends on the other known files. The file name identifies
            // the file on its own.
            let known = self.known_splits.get(index)?;
            return Some(Description {
                command,
                label: known
                    .path
                    .file_name()
                    .and_then(OsStr::to_str)
                    .unwrap_or(&known.category),
                enabled: true,
                selected: self.current_splits_path.as_ref() == Some(&known.path),
                disabled_reason: None,
            });
        }

        if let Command::OpenKnownLayout(index) = command {
            // Menus title these rows by `known_layout_rows`, which depends on
            // the other known layouts; the file name identifies it on its own.
            let path = self.known_layouts.get(index)?;
            return Some(Description {
                command,
                label: path.file_name().and_then(OsStr::to_str).unwrap_or_default(),
                enabled: true,
                selected: self.current_layout_path.as_ref() == Some(path),
                disabled_reason: None,
            });
        }

        if let Command::SetComparison(index) = command {
            let comparison = self.comparisons.get(index)?;
            return Some(Description {
                command,
                label: comparison,
                enabled: true,
                selected: comparison == &self.current_comparison,
                disabled_reason: None,
            });
        }

        self.describe_fixed(command, lang)
    }

    // Fixed controls borrow only immutable translation tables. Preserve that
    // lifetime for icon-button labels/tooltips instead of allocating owned
    // strings or unnecessarily tying those labels to the run snapshot.
    fn describe_fixed(&self, command: Command, lang: Lang) -> Option<Description<'static>> {
        let label = match command {
            Command::AutoSplitter => Label::AutoSplitterMenu,
            Command::EditSplits | Command::EditLayout => Label::Edit,
            Command::NewSplits | Command::NewLayout => Label::New,
            // With known files, opening one from a file is the last item of
            // the Open submenu rather than the Open item itself.
            Command::OpenSplits if !self.known_splits.is_empty() => Label::FromFile,
            Command::OpenLayout if !self.known_layouts.is_empty() => Label::FromFile,
            Command::OpenSplits | Command::OpenLayout => Label::Open,
            Command::SaveSplits | Command::SaveLayout => Label::Save,
            Command::SaveSplitsAs | Command::SaveLayoutAs => Label::SaveAs,
            Command::StartTimer => Label::StartTimer,
            Command::Split => Label::Split,
            Command::Reset => Label::Reset,
            Command::UndoSplit => Label::UndoSplit,
            Command::SkipSplit => Label::SkipSplit,
            Command::TogglePause => {
                if self.current_phase == TimerPhase::Paused {
                    Label::Resume
                } else {
                    Label::Pause
                }
            }
            Command::UndoAllPauses => Label::UndoAllPauses,
            Command::Settings => Label::Settings,
            Command::About => Label::About,
            Command::Exit => Label::Exit,
            Command::SetTimingMethod(TimingMethod::RealTime) => Label::RealTime,
            Command::SetTimingMethod(TimingMethod::GameTime) => Label::GameTime,
            Command::SetComparison(_)
            | Command::OpenKnownSplits(_)
            | Command::OpenKnownLayout(_) => return None,
        };

        let enabled = self.enabled(command);

        Some(Description {
            command,
            label: resolve(label, lang),
            enabled,
            selected: matches!(command, Command::SetTimingMethod(method) if method == self.current_timing_method),
            disabled_reason: (command == Command::EditSplits
                && self.current_phase != TimerPhase::NotRunning)
                .then(|| resolve(Label::EditWhileRunningError, lang)),
        })
    }

    // Keep availability here rather than repeating timer-phase checks in each
    // renderer. The control grid and standalone native items then agree even
    // for commands hidden by the context menu while no attempt is running.
    fn enabled(&self, command: Command) -> bool {
        match command {
            Command::StartTimer => {
                self.current_phase == TimerPhase::NotRunning && !self.editing_splits
            }
            Command::EditSplits => {
                self.current_phase == TimerPhase::NotRunning && !self.editing_auto_splitter
            }
            Command::AutoSplitter => {
                self.auto_splitter_active || self.current_phase == TimerPhase::NotRunning
            }
            Command::Split => self.current_phase == TimerPhase::Running,
            Command::UndoSplit => {
                self.current_phase == TimerPhase::Ended
                    || self.current_split_index.is_some_and(|index| index > 0)
            }
            Command::TogglePause => {
                matches!(self.current_phase, TimerPhase::Running | TimerPhase::Paused)
            }
            Command::Reset | Command::UndoAllPauses => self.current_phase != TimerPhase::NotRunning,
            Command::SkipSplit => self
                .current_split_index
                .is_some_and(|index| index + 1 < self.segment_count),
            Command::SetComparison(index) => index < self.comparisons.len(),
            Command::OpenKnownSplits(index) => index < self.known_splits.len(),
            Command::OpenKnownLayout(index) => index < self.known_layouts.len(),
            Command::NewSplits
            | Command::OpenSplits
            | Command::SaveSplits
            | Command::SaveSplitsAs
            | Command::EditLayout
            | Command::NewLayout
            | Command::OpenLayout
            | Command::SaveLayout
            | Command::SaveLayoutAs
            | Command::Settings
            | Command::About
            | Command::Exit
            | Command::SetTimingMethod(_) => true,
        }
    }

    pub fn timer_menu(&self, lang: Lang) -> TimerMenu {
        if self.current_phase == TimerPhase::NotRunning {
            return TimerMenu::Start;
        }

        // Availability is decided per control:
        // Undo/Skip inspect the run position separately from the pause/split phase.
        // Reset and Undo All Pauses remain callable for every active attempt.
        TimerMenu::Controls(
            [
                TimerControl::Split,
                TimerControl::UndoSplit,
                if self.current_phase == TimerPhase::Paused {
                    TimerControl::Resume
                } else {
                    TimerControl::Pause
                },
                TimerControl::Reset,
                TimerControl::SkipSplit,
                TimerControl::UndoAllPauses,
            ]
            .map(|control| {
                let description = self
                    .describe_fixed(control.action(), lang)
                    .expect("timer controls always have application-owned labels");

                TimerButton {
                    control,
                    label: description.label,
                    enabled: description.enabled,
                }
            }),
        )
    }

    /// The title of an Open submenu, which replaces the Open item while there
    /// are known files of its kind.
    pub fn open_submenu_title(lang: Lang) -> &'static str {
        resolve(Label::OpenSubmenu, lang)
    }

    /// The rows of `target`'s Open submenu: its known files, ordered by title
    /// ignoring case. Empty when none are known, and Open then stays an item.
    pub fn known_rows(&self, target: FileTarget) -> Vec<KnownRow> {
        match target {
            FileTarget::Splits => self.known_games(),
            FileTarget::Layout => self.known_layout_rows(),
        }
    }

    /// The known splits as Open submenu rows: one per game, ordered by title
    /// ignoring case. A game with one known file is that file's row, titled
    /// "Game - Category"; a game with several is a submenu of its categories.
    /// Files without a game name are rows of their own. Rows of the same menu
    /// that would read the same are told apart by their files; see
    /// [`distinguish`]. Empty when nothing is known.
    ///
    /// The separators are punctuation between authored names, not translated
    /// text, so they are the same in every language.
    fn known_games(&self) -> Vec<KnownRow> {
        let mut games = BTreeMap::<&str, Vec<usize>>::new();
        let mut files = Vec::new();

        for (index, known) in self.known_splits.iter().enumerate() {
            if known.game.is_empty() {
                files.push((index, file_row_label(known)));
            } else {
                games.entry(&known.game).or_default().push(index);
            }
        }

        let mut rows = Vec::new();

        for (game, mut indices) in games {
            if let [index] = indices[..] {
                files.push((index, file_row_label(&self.known_splits[index])));
                continue;
            }

            indices.sort_by(|&left, &right| {
                let (left, right) = (&self.known_splits[left], &self.known_splits[right]);
                caseless(&left.category, &right.category).then_with(|| left.path.cmp(&right.path))
            });

            let categories = indices
                .iter()
                .map(|&index| {
                    let known = &self.known_splits[index];
                    let label = if known.category.is_empty() {
                        file_name(&known.path)
                    } else {
                        known.category.clone()
                    };
                    (index, label)
                })
                .collect();

            rows.push(KnownRow::Categories {
                game: game.to_owned(),
                files: self.known_files(categories, &[]),
            });
        }

        let reserved: Vec<_> = rows.iter().map(KnownRow::title).collect();
        let files = self.known_files(files, &reserved);
        rows.extend(files.into_iter().map(KnownRow::File));
        rows.sort_by(|left, right| caseless(left.title(), right.title()));
        rows
    }

    /// The rows of one menu's known splits, given by index and label.
    fn known_files(&self, mut files: Vec<(usize, String)>, reserved: &[&str]) -> Vec<KnownFile> {
        distinguish(&mut files, |index| &self.known_splits[index].path, reserved);
        files
            .into_iter()
            .map(|(index, label)| self.known_file(index, label))
            .collect()
    }

    /// The known layouts as Open submenu rows, one per file. A layout holds
    /// no names, so its file name without the extension titles it. Where
    /// several known layouts share that title, the same disambiguation as
    /// splits supplies a leading ordinal and a distinguishing path suffix.
    fn known_layout_rows(&self) -> Vec<KnownRow> {
        let mut files: Vec<_> = self
            .known_layouts
            .iter()
            .enumerate()
            .map(|(index, path)| {
                (
                    index,
                    path.file_stem()
                        .map_or_else(|| display_path(path), display_name),
                )
            })
            .collect();
        distinguish(&mut files, |index| &self.known_layouts[index], &[]);
        let mut rows: Vec<_> = files
            .into_iter()
            .map(|(index, label)| {
                KnownRow::File(KnownFile {
                    command: Command::OpenKnownLayout(index),
                    label,
                    selected: self.current_layout_path.as_ref() == Some(&self.known_layouts[index]),
                })
            })
            .collect();

        rows.sort_by(|left, right| caseless(left.title(), right.title()));
        rows
    }

    fn known_file(&self, index: usize, label: String) -> KnownFile {
        KnownFile {
            command: Command::OpenKnownSplits(index),
            label,
            selected: self.current_splits_path.as_ref() == Some(&self.known_splits[index].path),
        }
    }

    pub fn file_menus(&self) -> [FileMenuDescription; 2] {
        [
            FileMenuDescription {
                target: FileTarget::Splits,
                dirty: self.splits_modified,
            },
            FileMenuDescription {
                target: FileTarget::Layout,
                dirty: self.layout_modified,
            },
        ]
    }
}

/// Disambiguate file rows against every authored label, including submenu
/// titles. A short ordinal leads generated labels so the distinguishing part
/// survives a menu's end ellipsis even for long common path/name prefixes.
/// Reserve all authored labels first: a generated label must never steal a
/// later row's original title. Frequency and membership tables keep rebuilds
/// linear in history size; paths are formatted only for actual collisions.
fn distinguish<'a, K: Copy>(
    entries: &mut [(K, String)],
    path: impl Fn(K) -> &'a Path,
    reserved: &[&str],
) {
    let mut counts = HashMap::new();
    for (_, label) in entries.iter() {
        *counts.entry(label.as_str()).or_insert(0_usize) += 1;
    }
    for &label in reserved {
        *counts.entry(label).or_insert(0) += 1;
    }
    let collisions: Vec<_> = entries
        .iter()
        .map(|(_, label)| counts[label.as_str()] > 1)
        .collect();
    if !collisions.iter().any(|&collision| collision) {
        return;
    }

    let mut suffixes = PathSuffix::default();
    for ((key, _), &collision) in entries.iter().zip(&collisions) {
        if collision {
            suffixes.insert(path(*key));
        }
    }

    let mut used: HashSet<String> = counts.into_keys().map(str::to_owned).collect();
    let mut ordinal = 1_usize;
    for ((key, label), collision) in entries.iter_mut().zip(collisions) {
        if !collision {
            continue;
        }
        let file = suffixes.label(path(*key));
        loop {
            let candidate = format!("[{ordinal}] {file} ({label})");
            ordinal += 1;
            if used.insert(candidate.clone()) {
                *label = candidate;
                break;
            }
        }
    }
}

/// Count reversed path components once, only for colliding rows. A shortest
/// unique suffix puts the differing directory before a long shared filename,
/// keeping useful identity visible without repeating a long common prefix.
/// The trie borrows paths from the immutable menu snapshot and takes linear
/// space/time in their total component count rather than comparing every pair.
#[derive(Default)]
struct PathSuffix<'a> {
    count: usize,
    children: HashMap<&'a OsStr, Self>,
}

impl<'a> PathSuffix<'a> {
    fn insert(&mut self, path: &'a Path) {
        let mut node = self;
        for component in path.components().rev() {
            node = node.children.entry(component.as_os_str()).or_default();
            node.count += 1;
        }
    }

    fn label(&self, path: &Path) -> String {
        let mut node = self;
        let mut suffix = Vec::new();
        for component in path.components().rev() {
            suffix.push(component);
            let Some(child) = node.children.get(component.as_os_str()) else {
                break;
            };
            node = child;
            if node.count == 1 {
                break;
            }
        }
        display_path(&suffix.into_iter().rev().collect::<PathBuf>())
    }
}

/// OsStr's debug representation escapes undecodable units, unlike display's
/// lossy replacement. Valid Unicode names retain their authored spelling.
fn display_name(name: &OsStr) -> String {
    name.to_str()
        .map_or_else(|| format!("{name:?}"), str::to_owned)
}

fn display_path(path: &Path) -> String {
    display_name(path.as_os_str())
}

/// The row of a game's only known file: its game and category, or whichever
/// of them it has, or its file name when it has neither.
fn file_row_label(known: &KnownSplits) -> String {
    match (known.game.is_empty(), known.category.is_empty()) {
        (false, false) => format!("{} - {}", known.game, known.category),
        (false, true) => known.game.clone(),
        (true, false) => known.category.clone(),
        (true, true) => file_name(&known.path),
    }
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map_or_else(|| display_path(path), display_name)
}

/// Alphabetical order as people read it: ignoring case, then exact text so
/// that names differing only in case still order the same way every time.
fn caseless(left: &str, right: &str) -> Ordering {
    left.chars()
        .flat_map(char::to_lowercase)
        .cmp(right.chars().flat_map(char::to_lowercase))
        .then_with(|| left.cmp(right))
}
