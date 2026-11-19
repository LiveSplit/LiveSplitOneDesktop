//! Owns persisted preferences, document history and startup timer integration.
//!
//! Live UI preferences and automatic-language observation belong to callers. Pass
//! the resolved persisted language to operations that create defaults or errors;
//! an uncommitted settings preview must not change those results. Shared access is
//! UI-thread confined, and callbacks must not reenter the same configuration borrow.
//! Loaded layouts need at least one component before their path or save permission
//! can be published; startup recovery and explicit-open rejection stay distinct.
//! Failed preference loads protect the original file from every write for the
//! session; recovery is re-evaluated only on the next application launch.

use crate::{
    appearance::ThemePreference,
    constants, document,
    file_replacement::{self, Contents},
    localization,
    the_run::TheRunSettings,
};
use directories::ProjectDirs;
use livesplit_core::{
    HotkeyConfig, HotkeySystem, Lang, Layout, Run, Timer, TimingMethod, event, hotkey,
    run::LinkedLayout,
};
use livesplit_gui::{diagnostics, dpi::LogicalSize};
use serde::{Deserialize, Serialize};
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    error::Error,
    fmt,
    fs::{self, create_dir_all},
    io::{self, Write},
    path::{Path, PathBuf},
    rc::Rc,
};

// SharedConfig keeps the existing shared ownership model, but it stops the rest
// of the app from depending on RefCell's borrow API directly. That keeps the
// mutation boundary explicit at call sites, which is enough to remove the
// FIXME without forcing a larger ownership rewrite through the window layer.
#[derive(Clone, Default)]
pub struct SharedConfig(Rc<RefCell<Config>>);

impl SharedConfig {
    /// Return the shared preferences and the file requiring a startup warning.
    pub fn load() -> (Self, Option<PathBuf>) {
        let (config, recovery_path) = Config::load();
        (Self(Rc::new(RefCell::new(config))), recovery_path)
    }

    pub fn read<R>(&self, f: impl FnOnce(&Config) -> R) -> R {
        f(&self.0.borrow())
    }

    pub fn update<R>(&self, f: impl FnOnce(&mut Config) -> R) -> R {
        f(&mut self.0.borrow_mut())
    }
}

type ConfigResult<T> = Result<T, Box<dyn Error>>;

/// One explicit Settings apply, including preferences and its hotkey bindings.
/// Values become active for the session even if their disk write fails; callers
/// must report that failure and let the user retry instead of implying persistence.
pub struct SettingsPreferences {
    pub hotkeys: HotkeyConfig,
    pub lang: Option<Lang>,
    pub theme: ThemePreference,
    pub always_on_top: bool,
    pub save_on_reset: bool,
    pub hardware_acceleration: bool,
    pub speedrun_com: bool,
    pub the_run: TheRunSettings,
}

#[cfg(test)]
type TestPreferenceWriter = Box<dyn Fn(&Config)>;

#[derive(Default, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub struct Config {
    #[cfg(test)]
    #[serde(skip)]
    test_writer: Option<TestPreferenceWriter>,
    #[serde(skip)]
    save_permission: ConfigSavePermission,
    #[serde(default)]
    splits: Splits,
    #[serde(default)]
    general: General,
    #[serde(default)]
    hotkeys: HotkeyConfig,
}

/// A failed load must not authorize later automatic writes of fallback values.
/// Keep this session-only: a repaired file is parsed afresh on the next launch.
#[derive(Default, PartialEq)]
enum ConfigSavePermission {
    #[default]
    Writable,
    RecoveryRequired,
}

#[derive(Debug)]
struct ConfigRecoveryRequired;

impl fmt::Display for ConfigRecoveryRequired {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Technical diagnostics use this text; Settings maps the typed failure
        // to localized recovery instructions before showing it to the user.
        f.write_str("configuration recovery is required before saving")
    }
}

impl Error for ConfigRecoveryRequired {}

/// Preferences remember the path to retry on launch. Only a successful read
/// or save associates the displayed document with that path. Keep the path's
/// existing scalar representation on disk and derive access anew each session.
#[derive(Deserialize, Serialize)]
#[serde(transparent)]
struct SelectedFile {
    path: PathBuf,
    #[serde(skip)]
    status: FileStatus,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum FileStatus {
    #[default]
    Unloaded,
    Imported,
    Native,
}

impl FileStatus {
    fn loaded(can_save: bool) -> Self {
        if can_save {
            Self::Native
        } else {
            Self::Imported
        }
    }
}

impl SelectedFile {
    fn loaded(path: PathBuf, can_save: bool) -> Self {
        Self {
            path,
            status: FileStatus::loaded(can_save),
        }
    }

    /// A failed load leaves the path available for retry. Only a successful
    /// parser can identify a source as imported or eligible for direct saves.
    fn restore<T>(
        &mut self,
        read: impl FnOnce(&Path) -> document::Result<(T, bool)>,
    ) -> document::Result<T> {
        self.status = FileStatus::Unloaded;
        let (document, can_save) = read(&self.path)?;
        self.status = FileStatus::loaded(can_save);
        Ok(document)
    }

    fn active_path(&self) -> Option<&Path> {
        (self.status != FileStatus::Unloaded).then_some(self.path.as_path())
    }

    fn direct_save_path(&self) -> Option<PathBuf> {
        (self.status == FileStatus::Native).then(|| self.path.clone())
    }
}

#[derive(Default, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
struct Splits {
    current: Option<SelectedFile>,
    /// Every splits file opened or saved here, by the game and category saved
    /// in it. Only reading or writing the file files it, never an unsaved edit
    /// of the run: an entry must describe the file it opens.
    #[serde(default)]
    history: BTreeMap<String, BTreeMap<String, BTreeSet<PathBuf>>>,
    #[serde(default)]
    remembered: BTreeMap<PathBuf, RememberedSplitsState>,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
struct RememberedSplitsState {
    timing_method: Option<TimingMethod>,
    comparison: Option<String>,
}

impl Splits {
    /// File the current file under `run`'s names, replacing wherever it was
    /// filed before. `run` must be the file's content as read or written.
    fn file_current(&mut self, run: &Run) {
        let Some(current) = self.current.as_ref().and_then(SelectedFile::active_path) else {
            return;
        };

        self.history.retain(|_, categories| {
            categories.retain(|_, paths| {
                paths.remove(current);
                !paths.is_empty()
            });
            !categories.is_empty()
        });

        self.history
            .entry(run.game_name().to_owned())
            .or_default()
            .entry(run.extended_category_name(false, false, true).to_string())
            .or_default()
            .insert(current.to_owned());
    }

    fn current_state(&self) -> Option<&RememberedSplitsState> {
        let current = self.current.as_ref()?.active_path()?;
        self.remembered.get(current)
    }

    fn current_state_mut(&mut self) -> Option<&mut RememberedSplitsState> {
        let current = self.current.as_ref()?.active_path()?;
        Some(self.remembered.entry(current.to_owned()).or_default())
    }

    fn capture_current_state(&mut self, timer: &Timer) {
        let Some(state) = self.current_state_mut() else {
            return;
        };

        state.timing_method = Some(timer.current_timing_method());
        state.comparison = Some(timer.current_comparison().to_owned());
    }

    fn apply_current_state(&self, timer: &mut Timer) {
        let Some(state) = self.current_state() else {
            return;
        };

        if let Some(timing_method) = state.timing_method {
            timer.set_current_timing_method(timing_method);
        }

        if let Some(comparison) = &state.comparison {
            // A saved comparison may have disappeared; retain the timer's valid default.
            let _ = timer.set_current_comparison(comparison.as_str());
        }
    }
}

#[derive(Default, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
struct General {
    layout: Option<SelectedFile>,
    /// Every layout file opened or saved here. Unlike splits, a layout holds
    /// no names to file it under, so the paths are the whole history.
    #[serde(default)]
    layout_history: BTreeSet<PathBuf>,
    lang: Option<String>,
    theme: Option<ThemePreference>,
    hardware_acceleration: Option<bool>,
    #[serde(default)]
    always_on_top: bool,
    #[serde(default)]
    save_on_reset: bool,
    #[serde(default)]
    the_run_gg_integration: TheRunSettings,
    #[serde(default)]
    speedrun_com_integration: Option<bool>,
    window_size: Option<WindowSize>,
}

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
struct WindowSize {
    width: f64,
    height: f64,
}

impl WindowSize {
    const fn new(width: f64, height: f64) -> Self {
        Self { width, height }
    }

    fn logical_size(self) -> LogicalSize<f64> {
        LogicalSize::new(self.width, self.height)
    }
}

impl General {
    /// Make `path` the current layout, read from or written to that file, and
    /// remember it. Return whether the stored selection or history changed.
    /// Direct-save eligibility is derived from the file on each load.
    fn set_layout(&mut self, path: PathBuf, can_save: bool) -> bool {
        let selection_changed = match &mut self.layout {
            Some(selected) if selected.path == path => {
                selected.status = FileStatus::loaded(can_save);
                false
            }
            selection => {
                *selection = Some(SelectedFile::loaded(path.clone(), can_save));
                true
            }
        };

        // Older preferences can select a layout without listing it in history.
        self.layout_history.insert(path) || selection_changed
    }

    /// Select the built-in layout and report whether this cleared a stored path.
    fn clear_layout(&mut self) -> bool {
        self.layout.take().is_some()
    }
}

fn default_main_window_size() -> LogicalSize<f64> {
    LogicalSize::new(constants::WIDTH as f64, constants::HEIGHT as f64)
}

impl Config {
    /// Load preferences without rewriting them. Failed loads use session defaults
    /// and return the protected path for an owned, nonfatal startup warning.
    pub fn load() -> (Self, Option<PathBuf>) {
        Self::load_from_path(&config_path())
    }

    /// Load the configured run, or create a default using the caller's language.
    pub fn parse_run_or_default(&mut self, lang: Lang) -> Run {
        let Some(selected) = &mut self.splits.current else {
            return document::default_run(lang);
        };
        match selected.restore(|path| document::read_run(path, lang)) {
            Ok(run) => {
                // Refile renamed runs and files opened before history existed.
                // The next preference write will persist the entry.
                self.splits.file_current(&run);
                run
            }
            Err(error) => {
                diagnostics::report(format_args!(
                    "Cannot load configured splits {}: {error}; using a default run",
                    selected.path.display()
                ));
                document::default_run(lang)
            }
        }
    }

    /// Resolve linked/configured layouts, using `lang` only for a default layout.
    pub fn parse_layout_or_default(&mut self, timer: &Timer, lang: Lang) -> Layout {
        self.parse_layout(timer)
            .unwrap_or_else(|| Layout::default_layout(lang))
    }

    pub fn main_window_size(&self) -> LogicalSize<f64> {
        self.general
            .window_size
            .map(WindowSize::logical_size)
            .unwrap_or_else(default_main_window_size)
    }

    pub fn set_main_window_size(&mut self, size: LogicalSize<f64>) -> bool {
        let next_size = WindowSize::new(size.width, size.height);

        if self.general.window_size == Some(next_size) {
            return false;
        }

        self.general.window_size = Some(next_size);
        true
    }

    pub fn selected_language(&self) -> Option<Lang> {
        localization::from_locale_opt(self.general.lang.as_deref())
    }

    pub fn selected_theme(&self) -> ThemePreference {
        self.general.theme.unwrap_or_default()
    }

    pub fn hardware_acceleration(&self) -> bool {
        self.general.hardware_acceleration.unwrap_or(true)
    }

    pub const fn always_on_top(&self) -> bool {
        self.general.always_on_top
    }

    pub const fn save_on_reset(&self) -> bool {
        self.general.save_on_reset
    }

    /// Missing preferences match the web default. This getter makes no requests.
    pub fn speedrun_com_enabled(&self) -> bool {
        self.general.speedrun_com_integration.unwrap_or(true)
    }

    pub fn the_run_settings(&self) -> TheRunSettings {
        self.general.the_run_gg_integration.clone()
    }

    pub fn set_the_run_settings(&mut self, settings: TheRunSettings) {
        self.general.the_run_gg_integration = settings;
    }

    pub fn configure_timer(&self, timer: &mut Timer) {
        self.splits.apply_current_state(timer);
    }

    pub fn configure_hotkeys<E>(&self, command_sink: E) -> hotkey::Result<HotkeySystem<E>>
    where
        E: event::CommandSink + Clone + Send + 'static,
    {
        // Hook creation and registration depend on the OS and other programs;
        // they are recoverable startup errors, not configuration invariants.
        HotkeySystem::with_config(command_sink, self.hotkeys)
    }

    pub const fn hotkeys(&self) -> HotkeyConfig {
        self.hotkeys
    }

    /// Apply values for this session and return the actual persistence outcome.
    /// A failed write keeps these values alongside any applied native hotkeys.
    /// Bindings are also saved when hooks remain unavailable, for a later session.
    /// Rolling back only configuration would leave a working hook inconsistent.
    /// Supply the resolved UI language for recovery instructions, including when
    /// the selected preference is Automatic. Failed startup loads require restart.
    pub fn apply_settings(
        &mut self,
        settings: SettingsPreferences,
        lang: Lang,
    ) -> ConfigResult<()> {
        self.apply_settings_to_path(settings, &config_path(), lang)
    }

    fn apply_settings_to_path(
        &mut self,
        settings: SettingsPreferences,
        path: &Path,
        lang: Lang,
    ) -> ConfigResult<()> {
        self.hotkeys = settings.hotkeys;
        self.general.lang = localization::get_locale_opt(settings.lang).map(str::to_owned);
        self.general.theme =
            (settings.theme != ThemePreference::Automatic).then_some(settings.theme);
        self.general.always_on_top = settings.always_on_top;
        self.general.save_on_reset = settings.save_on_reset;
        self.general.hardware_acceleration = Some(settings.hardware_acceleration);
        self.general.speedrun_com_integration = Some(settings.speedrun_com);
        self.set_the_run_settings(settings.the_run);
        self.write_config(path).map_err(|error| {
            if error.is::<ConfigRecoveryRequired>() {
                format!(
                    "{}\n\n{}",
                    localization::resolve(localization::Label::SettingsRecoveryRequired, lang),
                    path.display()
                )
                .into()
            } else {
                format!("{}: {error}", path.display()).into()
            }
        })
    }

    /// New Splits has no source or direct-save destination. Previously opened
    /// documents keep their history entries and remembered timer preferences.
    pub fn clear_current_splits(&mut self) {
        self.splits.current = None;
    }

    /// Select the default layout in memory. Its eventual window size belongs
    /// in the same preference write as the new selection.
    pub fn new_layout(&mut self, timer: Option<&mut Timer>, lang: Lang) -> Layout {
        self.general.clear_layout();

        if let Some(timer) = timer {
            timer.layout_path_changed(None::<&str>);
        }

        Layout::default_layout(lang)
    }

    /// Activate validated splits and their linked layout together in memory.
    /// The caller installs the returned layout and then persists both paths.
    pub fn apply_splits_file(
        &mut self,
        timer: &mut Timer,
        file: document::RunFile,
        lang: Lang,
    ) -> ConfigResult<Option<Layout>> {
        let (run, path, native, linked_layout) = file.into_parts();
        document::replace_run(timer, run, lang)?;

        self.splits.current = Some(SelectedFile::loaded(path, native));
        self.splits.apply_current_state(timer);
        // The file may be filed under other names, from an older version or
        // because it changed elsewhere; what was just read is what it holds.
        self.splits.file_current(timer.run());

        Ok(linked_layout.map(|layout| match layout {
            document::LayoutReplacement::Default => self.new_layout(None, lang),
            document::LayoutReplacement::File(file) => self.apply_layout_file(None, *file),
        }))
    }

    /// Publish only validated layout content and its matching source identity.
    pub fn apply_layout_file(
        &mut self,
        timer: Option<&mut Timer>,
        file: document::LayoutFile,
    ) -> Layout {
        let (layout, path, can_save) = file.into_parts();

        if let Some(timer) = timer {
            timer.layout_path_changed(path.to_str());
        }

        self.general.set_layout(path, can_save);
        layout
    }

    /// Imported formats need Save As until the first native splits file is
    /// written. The caller owns this path across the configuration update.
    pub fn direct_splits_save_path(&self) -> Option<PathBuf> {
        self.splits.current.as_ref()?.direct_save_path()
    }

    /// Record a successful write using the names and timing preferences from
    /// its snapshot. A later command can already have changed the live timer.
    pub fn record_splits_save(&mut self, path: PathBuf, source: &Timer) {
        self.splits.current = Some(SelectedFile::loaded(path, true));
        self.splits.capture_current_state(source);
        // Refile only the destination. After Save As the source, including
        // an imported file, still belongs under the names last read from it.
        self.splits.file_current(source.run());
        self.save_config();
    }

    /// Return the native layout destination. Imported layouts and defaults
    /// need a chosen path before their settings can be written.
    pub fn direct_layout_save_path(&self) -> Option<PathBuf> {
        self.general.layout.as_ref()?.direct_save_path()
    }

    /// File the layout only after its replacement succeeded. The saved size
    /// belongs to the same preferences snapshot as the destination.
    pub fn record_layout_save(&mut self, path: PathBuf, window_size: LogicalSize<f64>) {
        self.general.set_layout(path, true);
        self.set_main_window_size(window_size);
        self.persist();
    }

    pub fn set_comparison(&mut self, comparison: String) -> bool {
        let Some(state) = self.splits.current_state_mut() else {
            return false;
        };

        if state.comparison.as_deref() == Some(comparison.as_str()) {
            return false;
        }

        state.comparison = Some(comparison);
        true
    }

    pub fn set_timing_method(&mut self, timing_method: TimingMethod) -> bool {
        let Some(state) = self.splits.current_state_mut() else {
            return false;
        };

        if state.timing_method == Some(timing_method) {
            return false;
        }

        state.timing_method = Some(timing_method);
        true
    }

    pub fn current_splits_path(&self) -> Option<PathBuf> {
        self.current_splits().map(Path::to_owned)
    }

    /// Start Open where the user last selected a file, including when they
    /// may need to locate a file that moved. Save As uses the active path.
    pub fn last_selected_path(&self, kind: document::Kind) -> Option<PathBuf> {
        Some(self.selected_file(kind)?.path.clone())
    }

    /// Imports are converted on save. Their source remains the Open selection
    /// until the user has saved a native copy successfully.
    pub fn save_as_location(&self, kind: document::Kind) -> Option<PathBuf> {
        let file = self.selected_file(kind)?;
        match file.status {
            FileStatus::Unloaded => None,
            FileStatus::Imported => kind.import_save_location(&file.path),
            FileStatus::Native => Some(file.path.clone()),
        }
    }

    fn selected_file(&self, kind: document::Kind) -> Option<&SelectedFile> {
        match kind {
            document::Kind::Splits => self.splits.current.as_ref(),
            document::Kind::Layout => self.general.layout.as_ref(),
        }
    }

    /// The open splits file's path, borrowed for comparisons that must not
    /// allocate, such as the native menu's change checks.
    pub fn current_splits(&self) -> Option<&Path> {
        self.splits.current.as_ref()?.active_path()
    }

    /// Every splits file opened or saved here, as (game, category, path), by
    /// game, then category, then path. A file appears under the game and
    /// category its run had when it was last opened or saved.
    pub fn known_splits(&self) -> impl Iterator<Item = (&str, &str, &Path)> {
        self.splits.history.iter().flat_map(|(game, categories)| {
            categories.iter().flat_map(move |(category, paths)| {
                paths
                    .iter()
                    .map(move |path| (game.as_str(), category.as_str(), path.as_path()))
            })
        })
    }

    pub fn current_layout_path(&self) -> Option<PathBuf> {
        self.current_layout().map(Path::to_owned)
    }

    /// The open layout file's path, borrowed for comparisons that must not
    /// allocate, such as the native menu's change checks.
    pub fn current_layout(&self) -> Option<&Path> {
        self.general.layout.as_ref()?.active_path()
    }

    /// Every layout file opened or saved here, by path.
    pub fn known_layouts(&self) -> impl Iterator<Item = &Path> {
        self.general.layout_history.iter().map(PathBuf::as_path)
    }

    /// Check a captured menu path against the current history. A splits file
    /// can move to another game or category after a save and still be known.
    pub fn knows_file(&self, kind: document::Kind, path: &Path) -> bool {
        match kind {
            document::Kind::Splits => self
                .splits
                .history
                .values()
                .flat_map(BTreeMap::values)
                .any(|paths| paths.contains(path)),
            document::Kind::Layout => self.general.layout_history.contains(path),
        }
    }

    pub fn persist(&self) {
        self.save_config();
    }

    fn load_from_path(path: &Path) -> (Self, Option<PathBuf>) {
        let buf = match fs::read(path) {
            Ok(buf) => buf,
            // No saved configuration is the normal first-launch case.
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return (Self::default(), None);
            }
            Err(error) => {
                diagnostics::report(format_args!(
                    "Cannot read configuration {}: {error}; using session defaults without saving",
                    path.display()
                ));
                return Self::recovery_defaults(path);
            }
        };

        match serde_saphyr::from_slice_with_options(&buf, Self::yaml_options()) {
            Ok(config) => (config, None),
            Err(error) => {
                // YAML errors can echo the offending scalar, including an upload
                // key. Its location is enough to diagnose the rejected file;
                // neither diagnostics nor the startup dialog receive its text.
                match error.location() {
                    Some(location) => diagnostics::report(format_args!(
                        "Cannot parse configuration {} at line {}, column {}; using session defaults without saving",
                        path.display(),
                        location.line(),
                        location.column()
                    )),
                    None => diagnostics::report(format_args!(
                        "Cannot parse configuration {}; using session defaults without saving",
                        path.display()
                    )),
                }
                Self::recovery_defaults(path)
            }
        }
    }

    /// Parse the preferences as leniently as serde_yaml did, which wrote
    /// every existing file. A file rejected here sends the session to
    /// defaults with saving blocked, so anything serde_yaml accepted must
    /// keep loading:
    ///
    /// - Repeated keys go to the receiving type as serde_yaml passed them:
    ///   maps keep the last entry, and keys that only compare equal as
    ///   integers (`0xB` and `11` as game names) stay distinct strings.
    ///   serde-saphyr's default rejects both.
    /// - `<<` is an ordinary key. serde_yaml wrote a category named `<<`
    ///   unquoted, which serde-saphyr would otherwise expand as a YAML 1.1
    ///   merge of the paths filed under it, and reject.
    /// - No size budget. The histories grow with every file opened and are
    ///   never pruned, so a long-lived file can exceed the default budget's
    ///   node count, and a file the application wrote itself would then fail
    ///   on the next launch. The file is the user's own; alias expansion
    ///   keeps its separate limits.
    fn yaml_options() -> serde_saphyr::Options {
        serde_saphyr::options! {
            budget: None,
            duplicate_keys: serde_saphyr::DuplicateKeyPolicy::PassThrough,
            merge_keys: serde_saphyr::MergeKeyPolicy::AsOrdinary,
            // The receiver's string type determines interpretation, as in
            // serde_yaml: null-like categories, paths and explicitly tagged
            // numeric names retain their scalar spelling. Option nulls do not.
            scalar_text_for_strings: true,
            // Unknown preferences are ignored even when they contain NaN or
            // infinity. Type inference must not reject a value being skipped.
            non_finite_float_policy: serde_saphyr::NonFiniteFloatPolicy::PassThrough,
        }
    }

    fn recovery_defaults(path: &Path) -> (Self, Option<PathBuf>) {
        (
            Self {
                save_permission: ConfigSavePermission::RecoveryRequired,
                ..Self::default()
            },
            Some(path.to_owned()),
        )
    }

    /// In-memory document fixtures must never persist their accepted file paths
    /// into the maintainer's preferences. Exercise the existing write guard.
    #[cfg(test)]
    pub fn session_defaults_for_test() -> Self {
        Self {
            save_permission: ConfigSavePermission::RecoveryRequired,
            ..Self::default()
        }
    }

    /// Substitute an instance-local writer to observe the complete preferences
    /// at the persistence boundary without touching the user's configuration.
    #[cfg(test)]
    pub fn set_test_writer(&mut self, write: impl Fn(&Self) + 'static) {
        self.test_writer = Some(Box::new(write));
    }

    fn save_config(&self) {
        #[cfg(test)]
        if let Some(write) = &self.test_writer {
            write(self);
            return;
        }

        let path = config_path();

        if let Err(error) = self.write_config(&path) {
            // Preferences must not stop timing when storage is unavailable.
            // Keep the existing caller policy while making failed persistence
            // diagnosable without printing private configuration contents.
            diagnostics::report(format_args!(
                "Cannot save configuration {}: {error}",
                path.display()
            ));
        }
    }

    fn write_config(&self, path: &Path) -> ConfigResult<()> {
        // This guard belongs at the final shared write boundary, not just in
        // load(): resizes, file workflows and Settings all persist preferences.
        // Do not re-enable writes if the file becomes readable or is moved in
        // this session: these values still came from defaults, not that file.
        if self.save_permission == ConfigSavePermission::RecoveryRequired {
            return Err(ConfigRecoveryRequired.into());
        }

        let parent = path
            .parent()
            .ok_or_else(|| io::Error::other("configuration path has no parent"))?;
        create_dir_all(parent)?;
        let buf = serde_saphyr::to_string(self)?;
        file_replacement::write(path, Contents::Preferences, |file| {
            file.write_all(buf.as_bytes())
        })?;
        Ok(())
    }

    fn parse_layout(&mut self, timer: &Timer) -> Option<Layout> {
        if let Some(linked_layout) = timer.run().linked_layout() {
            match linked_layout {
                LinkedLayout::Default => {
                    if self.general.clear_layout() {
                        self.save_config();
                    }
                    return None;
                }
                LinkedLayout::Path(path) => {
                    if let Ok((layout, can_save)) = document::read_layout(Path::new(path))
                        .inspect_err(|error| {
                            diagnostics::report(format_args!(
                                "Cannot load linked layout {path}: {error}; trying the configured layout"
                            ));
                        })
                    {
                        if self.general.set_layout(path.into(), can_save) {
                            self.save_config();
                        }
                        return Some(layout);
                    }
                }
            }
        }

        let selected = self.general.layout.as_mut()?;
        let layout = selected
            .restore(document::read_layout)
            .inspect_err(|error| {
                diagnostics::report(format_args!(
                    "Cannot load configured layout {}: {error}; using the default layout",
                    selected.path.display()
                ));
            })
            .ok()?;
        // A layout opened before the history existed is remembered now, so the
        // one the timer starts with is known without opening it again.
        // Persisted with the next write.
        if !self.general.layout_history.contains(&selected.path) {
            self.general.layout_history.insert(selected.path.clone());
        }
        Some(layout)
    }
}

fn config_path() -> PathBuf {
    ProjectDirs::from("org", "LiveSplit", "LiveSplit One")
        .map(|dirs| dirs.data_local_dir().join("config.yml"))
        .unwrap_or_else(|| PathBuf::from("config.yml"))
}

#[cfg(test)]
mod tests {
    //! Language inputs and file recovery through instance-owned configurations.
    //!
    //! Fixtures use temporary files, never maintainer data or global language.
    //! Rejected opens are checked before calling operations that could persist
    //! accepted paths; regression failures must not write application preferences.

    use crate::{
        config::*,
        document::default_run,
        localization::{Label, SUPPORTED_LANGUAGES, get_locale_opt, locale, resolve},
        shared_layout::SharedLayout,
    };

    use livesplit_core::{
        SharedTimer,
        layout::{self, LayoutSettings},
        run::saver::livesplit,
    };
    use std::{assert_matches, cell::Cell, slice};

    fn remembered(path: PathBuf) -> SelectedFile {
        SelectedFile {
            path,
            status: FileStatus::Unloaded,
        }
    }

    impl Config {
        fn open_splits(
            &mut self,
            timer: &mut Timer,
            path: PathBuf,
            lang: Lang,
        ) -> ConfigResult<Option<Layout>> {
            self.apply_splits_file(timer, document::RunFile::read(path, lang)?, lang)
        }

        fn open_layout(&mut self, timer: Option<&mut Timer>, path: &Path) -> ConfigResult<Layout> {
            Ok(self.apply_layout_file(timer, document::LayoutFile::read(path.into())?))
        }
    }

    #[test]
    fn speedrun_com_defaults_to_enabled_and_round_trips_an_explicit_choice() {
        let defaults: super::Config = serde_saphyr::from_str("{}").unwrap();
        assert!(defaults.speedrun_com_enabled());

        for enabled in [false, true] {
            let serialized = format!("general:\n  speedrun-com-integration: {enabled}\n");
            let config: super::Config = serde_saphyr::from_str(&serialized).unwrap();
            assert_eq!(config.speedrun_com_enabled(), enabled);
            let round_trip: super::Config =
                serde_saphyr::from_str(&serde_saphyr::to_string(&config).unwrap()).unwrap();
            assert_eq!(round_trip.speedrun_com_enabled(), enabled);
        }
    }

    #[test]
    fn first_launch_uses_writable_defaults_without_creating_a_file_on_load() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("config.yml");
        let (config, warning) = Config::load_from_path(&path);

        assert!(warning.is_none());
        assert!(!path.exists());
        config.write_config(&path).unwrap();
        let (loaded, warning) = Config::load_from_path(&path);
        assert!(warning.is_none());

        assert_eq!(
            serde_saphyr::to_string(&loaded).unwrap(),
            serde_saphyr::to_string(&config).unwrap()
        );
    }

    /// Every preference as serde_yaml 0.9 wrote it, which every earlier
    /// version used. Users' files must keep loading after the YAML crate
    /// changed, and survive being saved again.
    const SAVED_BY_SERDE_YAML: &str = r#"splits:
  current: /speed runs/a.lss
  history:
    Game:
      Any% (No Major Glitches):
      - C:\Runs\b.lss
      - /speed runs/a.lss
  remembered:
    C:\Runs\b.lss:
      timing-method: RealTime
      comparison: null
    /speed runs/a.lss:
      timing-method: GameTime
      comparison: Best Segments
general:
  layout: /speed runs/layout.ls1l
  layout-history:
  - /speed runs/layout.ls1l
  lang: de
  theme: dark
  hardware-acceleration: false
  always-on-top: true
  save-on-reset: true
  the-run-gg-integration:
    upload-key: 'fixture: key'
    live-tracking: false
    stats-uploading: true
  speedrun-com-integration: false
  window-size:
    width: 300.5
    height: 500.0
hotkeys:
  split: Ctrl + Numpad1
  reset: null
  undo: Numpad8
  skip: Numpad2
  pause: Numpad5
  undo_all_pauses: null
  previous_comparison: Numpad4
  next_comparison: Numpad6
  toggle_timing_method: null
"#;

    #[track_caller]
    fn assert_saved_by_serde_yaml(config: &Config) {
        let a = Path::new("/speed runs/a.lss");
        let b = Path::new(r"C:\Runs\b.lss");

        assert_eq!(config.splits.current.as_ref().unwrap().path, a);
        assert_eq!(
            config.splits.history["Game"]["Any% (No Major Glitches)"],
            BTreeSet::from([a.to_owned(), b.to_owned()])
        );
        let remembered = &config.splits.remembered;
        assert!(remembered[a].timing_method == Some(TimingMethod::GameTime));
        assert_eq!(remembered[a].comparison.as_deref(), Some("Best Segments"));
        assert!(remembered[b].timing_method == Some(TimingMethod::RealTime));
        assert_eq!(remembered[b].comparison, None);

        let general = &config.general;
        assert_eq!(
            general.layout.as_ref().unwrap().path,
            Path::new("/speed runs/layout.ls1l")
        );
        assert_eq!(general.layout_history.len(), 1);
        assert_eq!(general.lang.as_deref(), Some("de"));
        assert_eq!(general.theme, Some(ThemePreference::Dark));
        assert_eq!(general.hardware_acceleration, Some(false));
        assert!(general.always_on_top && general.save_on_reset);
        assert_eq!(general.the_run_gg_integration.upload_key, "fixture: key");
        assert!(!general.the_run_gg_integration.live_tracking);
        assert!(general.the_run_gg_integration.stats_uploading);
        assert_eq!(general.speedrun_com_integration, Some(false));
        assert!(general.window_size == Some(WindowSize::new(300.5, 500.0)));

        assert_eq!(
            config.hotkeys.split,
            Some("Ctrl + Numpad1".parse().unwrap())
        );
        assert_eq!(config.hotkeys.reset, None);
        assert_eq!(config.hotkeys.undo, Some("Numpad8".parse().unwrap()));
        assert_eq!(config.hotkeys.toggle_timing_method, None);
    }

    #[test]
    fn files_saved_with_serde_yaml_load_and_survive_saving_again() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("config.yml");
        fs::write(&path, SAVED_BY_SERDE_YAML).unwrap();

        let (config, warning) = Config::load_from_path(&path);
        assert!(warning.is_none());
        assert_saved_by_serde_yaml(&config);

        config.write_config(&path).unwrap();
        let (reloaded, warning) = Config::load_from_path(&path);
        assert!(warning.is_none());
        assert_saved_by_serde_yaml(&reloaded);
    }

    /// Load `yaml` as the preferences file, which must not need recovery.
    #[track_caller]
    fn load_accepted(yaml: &str) -> Config {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("config.yml");
        fs::write(&path, yaml).unwrap();
        let (config, warning) = Config::load_from_path(&path);
        assert!(warning.is_none(), "the file needs recovery:\n{yaml}");
        config
    }

    #[test]
    fn keys_serde_yaml_accepted_stay_accepted() {
        // A category named `<<`, as serde_yaml wrote it, is no merge key.
        let config =
            load_accepted("splits:\n  history:\n    Game:\n      <<:\n      - /runs/merge.lss\n");
        assert_eq!(
            config.splits.history["Game"]["<<"],
            BTreeSet::from([PathBuf::from("/runs/merge.lss")])
        );

        // Repeated keys keep the last entry, and numerically equal spellings
        // stay distinct names.
        let config = load_accepted(
            "splits:\n  history:\n    Game:\n      Any%: [/runs/first.lss]\n      Any%: [/runs/last.lss]\n    0xB: {Any%: [/runs/hex.lss]}\n    11: {Any%: [/runs/decimal.lss]}\n",
        );
        let history = &config.splits.history;
        assert_eq!(
            history["Game"]["Any%"],
            BTreeSet::from([PathBuf::from("/runs/last.lss")])
        );
        assert!(history.contains_key("0xB") && history.contains_key("11"));
    }

    #[test]
    fn an_empty_upload_key_is_no_upload_key() {
        for empty in ["", " ~", " null"] {
            let config = load_accepted(&format!(
                "general:\n  the-run-gg-integration:\n    upload-key:{empty}\n    live-tracking: false\n"
            ));
            let the_run = &config.general.the_run_gg_integration;
            assert_eq!(the_run.upload_key, "");
            assert!(!the_run.live_tracking);
        }
    }

    #[test]
    fn typed_scalar_names_and_paths_preserve_serde_yaml_spellings() {
        for (key, text) in [
            ("null", "null"),
            ("~", "~"),
            ("!!int 11", "11"),
            ("!!bool true", "true"),
        ] {
            let config = load_accepted(&format!(
                "splits:\n  history:\n    {key}:\n      {key}: [{key}]\ngeneral:\n  layout-history: [{key}]\n"
            ));
            assert_eq!(
                config.splits.history[text][text],
                BTreeSet::from([PathBuf::from(text)])
            );
            assert!(config.general.layout_history.contains(Path::new(text)));
        }
    }

    #[test]
    fn unknown_nonfinite_preferences_are_skipped() {
        for value in [".nan", ".inf", "-.inf", "{nested: [.nan, .inf]}"] {
            let config = load_accepted(&format!(
                "unused: {value}\ngeneral:\n  save-on-reset: true\n"
            ));
            assert!(config.general.save_on_reset);
        }
    }

    #[test]
    fn long_histories_the_application_saved_load_again() {
        // Each path is filed in the history and remembered with its state,
        // several hundred thousand YAML nodes in all.
        const PATHS: usize = 40_000;
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("config.yml");
        let mut config = Config::default();

        for index in 0..PATHS {
            let run = PathBuf::from(format!("/runs/{index}.lss"));
            config.splits.remembered.insert(
                run.clone(),
                RememberedSplitsState {
                    timing_method: Some(TimingMethod::RealTime),
                    comparison: Some("Personal Best".to_owned()),
                },
            );
            config
                .splits
                .history
                .entry("Game".to_owned())
                .or_default()
                .entry("Any%".to_owned())
                .or_default()
                .insert(run);
        }

        config.write_config(&path).unwrap();
        let (reloaded, warning) = Config::load_from_path(&path);
        assert!(warning.is_none());
        assert_eq!(reloaded.splits.remembered.len(), PATHS);
        assert_eq!(reloaded.splits.history["Game"]["Any%"].len(), PATHS);
    }

    #[test]
    fn valid_config_load_preserves_original_bytes_and_keeps_writes_enabled() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("config.yml");
        // Comments and an unknown field distinguish the saved bytes from a
        // serialization of the parsed value, even when preferences are valid.
        let original = b"# keep this comment\ngeneral:\n  theme: light\nfuture-option: 1\n";
        fs::write(&path, original).unwrap();
        let (mut config, warning) = Config::load_from_path(&path);

        assert!(warning.is_none());
        assert_eq!(config.selected_theme(), ThemePreference::Light);
        assert_eq!(fs::read(&path).unwrap(), original);
        config.general.theme = Some(ThemePreference::Dark);
        config.write_config(&path).unwrap();
        let (loaded, warning) = Config::load_from_path(&path);
        assert!(warning.is_none());
        assert_eq!(loaded.selected_theme(), ThemePreference::Dark);
    }

    #[test]
    fn malformed_config_uses_usable_defaults_and_blocks_every_write_until_restart() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("config.yml");

        for original in [
            b"general: [".as_slice(),
            b"general:\n  always-on-top: fixture.private-upload-key\n",
            b"\xff\xfe\x00",
        ] {
            fs::write(&path, original).unwrap();
            let (mut config, warning) = Config::load_from_path(&path);
            assert_eq!(warning.as_deref(), Some(path.as_path()));
            assert_eq!(fs::read(&path).unwrap(), original);

            for &lang in SUPPORTED_LANGUAGES {
                let run = config.parse_run_or_default(lang);
                let mut timer = Timer::new(run).unwrap();
                let layout = config.parse_layout_or_default(&timer, lang);
                assert!(!layout.components.is_empty());
                assert!(config.direct_splits_save_path().is_none());
                assert!(config.direct_layout_save_path().is_none());
                timer.start().unwrap();

                // The same final boundary serves automatic persistence and an
                // explicit Settings apply; defaults cannot authorize either.
                config.set_main_window_size(LogicalSize::new(600.0, 700.0));

                assert!(
                    config
                        .write_config(&path)
                        .unwrap_err()
                        .is::<ConfigRecoveryRequired>()
                );

                let error = config
                    .apply_settings_to_path(
                        SettingsPreferences {
                            hotkeys: HotkeyConfig::default(),
                            lang: Some(lang),
                            theme: ThemePreference::Light,
                            always_on_top: false,
                            save_on_reset: false,
                            hardware_acceleration: false,
                            speedrun_com: false,
                            the_run: TheRunSettings::default(),
                        },
                        &path,
                        lang,
                    )
                    .unwrap_err()
                    .to_string();
                assert!(error.contains(resolve(Label::SettingsRecoveryRequired, lang)));
                assert!(error.contains(&path.display().to_string()));
                assert!(!error.contains("fixture.private-upload-key"));
                assert_eq!(config.selected_theme(), ThemePreference::Light);

                assert_eq!(
                    get_locale_opt(config.selected_language()),
                    Some(locale(lang))
                );

                assert_eq!(fs::read(&path).unwrap(), original);
            }

            // Moving the bad file is an explicit recovery action. This running
            // session still cannot replace it, but a new load enables saving.
            let backup = directory.path().join("config.yml.backup");
            fs::rename(&path, &backup).unwrap();
            assert!(config.write_config(&path).is_err());
            assert!(!path.exists());
            let (restarted, warning) = Config::load_from_path(&path);
            assert!(warning.is_none());
            restarted.write_config(&path).unwrap();
            assert_eq!(fs::read(&backup).unwrap(), original);
            fs::remove_file(backup).unwrap();
        }
    }

    #[test]
    fn unreadable_config_is_protected_even_if_repaired_during_the_session() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("config.yml");
        // Reading a directory fails without OS-specific permission changes or
        // touching real preferences, including when tests run as an administrator.
        fs::create_dir(&path).unwrap();
        let (config, warning) = Config::load_from_path(&path);
        assert_eq!(warning.as_deref(), Some(path.as_path()));
        assert!(config.write_config(&path).is_err());
        assert!(path.is_dir());

        fs::remove_dir(&path).unwrap();
        let repaired = b"general:\n  theme: light\n";
        fs::write(&path, repaired).unwrap();
        assert!(config.write_config(&path).is_err());
        assert_eq!(fs::read(&path).unwrap(), repaired);

        let (restarted, warning) = Config::load_from_path(&path);
        assert!(warning.is_none());
        assert_eq!(restarted.selected_theme(), ThemePreference::Light);
        restarted.write_config(&path).unwrap();

        assert!(
            !fs::read_to_string(path)
                .unwrap()
                .contains("save-permission")
        );
    }

    #[track_caller]
    fn empty_layout_files(directory: &Path) -> [(PathBuf, Vec<u8>); 2] {
        let mut json = Vec::new();
        Layout::new().settings().write_json(&mut json).unwrap();
        let files = [
            (directory.join("empty.ls1l"), json),
            (
                directory.join("empty.lsl"),
                b"<Layout><Components></Components></Layout>".to_vec(),
            ),
        ];

        for (path, contents) in &files {
            fs::write(path, contents).unwrap();
        }

        files
    }

    #[track_caller]
    fn assert_empty_layout_rejected(path: &Path) {
        let Err(error) = document::read_layout(path) else {
            panic!("a layout with no components must be rejected at the file boundary");
        };
        assert_matches!(
            error.downcast_ref::<layout::parser::Error>(),
            Some(layout::parser::Error::Empty)
        );
    }

    #[track_caller]
    fn layout_bytes(settings: &LayoutSettings) -> Vec<u8> {
        let mut bytes = Vec::new();
        settings.write_json(&mut bytes).unwrap();
        bytes
    }

    #[test]
    fn empty_layout_files_are_rejected_before_loading() {
        let directory = tempfile::tempdir().unwrap();

        for (path, original) in empty_layout_files(directory.path()) {
            assert_empty_layout_rejected(&path);
            assert_eq!(fs::read(path).unwrap(), original);
        }
    }

    #[test]
    fn startup_empty_layouts_use_editable_defaults_and_keep_the_rejected_files() {
        let directory = tempfile::tempdir().unwrap();

        for (path, original) in empty_layout_files(directory.path()) {
            // A regression must fail before a mistakenly accepted linked path
            // could reach configuration persistence in the public load flow.
            assert_empty_layout_rejected(&path);

            for &lang in SUPPORTED_LANGUAGES {
                for linked in [false, true] {
                    let mut config = Config::default();
                    config.general.layout =
                        (!linked).then(|| SelectedFile::loaded(path.clone(), true));
                    let mut run = default_run(lang);

                    if linked {
                        run.set_linked_layout(Some(LinkedLayout::Path(
                            path.to_str().unwrap().to_owned(),
                        )));
                    }

                    let timer = Timer::new(run).unwrap();
                    let recovered = config.parse_layout_or_default(&timer, lang);
                    let expected = layout_bytes(&Layout::default_layout(lang).settings());
                    assert_eq!(layout_bytes(&recovered.settings()), expected);
                    assert!(config.direct_layout_save_path().is_none());
                    assert_eq!(
                        config.general.layout.as_ref().map(|file| &file.path),
                        (!linked).then_some(&path)
                    );

                    // Exercise the same editor session/cancel storage as the UI,
                    // without fonts, native windows or a GPU. The recovery must
                    // satisfy its non-empty invariant and retain its snapshot.
                    let shared = SharedLayout::new(recovered, config.main_window_size());
                    let original_count = shared.settings().components.len();
                    shared.open_editor();

                    assert!(
                        shared
                            .try_with_editor_mut(|editor| editor.duplicate_component())
                            .is_some()
                    );

                    shared.mark_editor_modified();
                    assert_eq!(shared.settings().components.len(), original_count + 1);
                    shared.close_editor_and_discard();
                    assert_eq!(layout_bytes(&shared.settings()), expected);
                    assert!(!shared.is_modified());
                }
            }

            assert_eq!(fs::read(path).unwrap(), original);
        }
    }

    #[test]
    fn explicit_empty_layout_open_keeps_the_previous_paths_and_save_permission() {
        let directory = tempfile::tempdir().unwrap();
        let previous = directory.path().join("previous.ls1l");

        for (path, original) in empty_layout_files(directory.path()) {
            assert_empty_layout_rejected(&path);
            let mut config = Config::default();
            config.general.layout = Some(SelectedFile::loaded(previous.clone(), true));
            let before = serde_saphyr::to_string(&config).unwrap();
            let mut run = default_run(Lang::English);
            run.set_linked_layout(Some(LinkedLayout::Path(previous.to_str().unwrap().into())));
            let mut timer = Timer::new(run).unwrap();

            // Only successful opens publish a layout to the main window. Error
            // results must leave both its current path and the run's link alone.
            assert!(config.open_layout(Some(&mut timer), &path).is_err());
            assert_eq!(serde_saphyr::to_string(&config).unwrap(), before);
            assert!(config.direct_layout_save_path().is_some());
            assert_matches!(
                timer.run().linked_layout(),
                Some(LinkedLayout::Path(path)) if Path::new(path) == previous
            );
            assert_eq!(fs::read(path).unwrap(), original);
        }
    }

    #[test]
    fn empty_linked_layout_falls_back_to_a_valid_configured_layout_at_startup() {
        let directory = tempfile::tempdir().unwrap();
        let configured_path = directory.path().join("configured.ls1l");

        for (path, original) in empty_layout_files(directory.path()) {
            assert_empty_layout_rejected(&path);

            for &lang in SUPPORTED_LANGUAGES {
                let mut configured = Layout::default_layout(lang);
                // A distinct usable layout proves recovery chose the configured
                // file rather than silently replacing it with another default.
                configured.components.truncate(1);
                let contents = layout_bytes(&configured.settings());
                fs::write(&configured_path, &contents).unwrap();
                let mut config = Config::default();
                config.general.layout = Some(remembered(configured_path.clone()));
                let mut run = default_run(lang);
                run.set_linked_layout(Some(LinkedLayout::Path(path.to_str().unwrap().into())));
                let timer = Timer::new(run).unwrap();
                let loaded = config.parse_layout_or_default(&timer, lang);
                assert_eq!(layout_bytes(&loaded.settings()), contents);
                assert!(config.direct_layout_save_path().is_some());
                assert_eq!(config.current_layout(), Some(configured_path.as_path()));
                assert_eq!(fs::read(&configured_path).unwrap(), contents);
            }

            assert_eq!(fs::read(path).unwrap(), original);
        }
    }

    #[test]
    fn explicit_empty_splits_open_keeps_the_previous_run_and_configuration() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("empty.lss");
        let previous = directory.path().join("previous.lss");
        let mut contents = String::new();
        livesplit::save_run(&Run::new(), &mut contents).unwrap();
        fs::write(&path, &contents).unwrap();

        for &lang in SUPPORTED_LANGUAGES {
            let mut config = Config::default();
            config.splits.current = Some(SelectedFile::loaded(previous.clone(), true));
            let before = serde_saphyr::to_string(&config).unwrap();
            let mut run = default_run(lang);
            run.set_game_name("fixture.previous-game");
            run.set_category_name("fixture.previous-category");
            run.segment_mut(0).set_name("fixture.previous-segment");
            let mut original_run = String::new();
            livesplit::save_run(&run, &mut original_run).unwrap();
            let mut timer = Timer::new(run).unwrap();
            let Err(error) = config.open_splits(&mut timer, path.clone(), lang) else {
                panic!("empty splits cannot replace the current run");
            };
            let mut retained_run = String::new();
            livesplit::save_run(timer.run(), &mut retained_run).unwrap();
            assert_eq!(error.to_string(), resolve(Label::EmptySplitsError, lang));
            assert_eq!(retained_run, original_run);
            assert_eq!(serde_saphyr::to_string(&config).unwrap(), before);
            assert!(config.direct_splits_save_path().is_some());
        }

        assert_eq!(fs::read_to_string(path).unwrap(), contents);
    }

    /// A run saved to `path` under these names; the history files it there.
    #[track_caller]
    fn write_named_run(path: &Path, game: &str, category: &str) -> Run {
        let mut run = default_run(Lang::English);
        run.set_game_name(game);
        run.set_category_name(category);
        let mut contents = String::new();
        livesplit::save_run(&run, &mut contents).unwrap();
        fs::write(path, contents).unwrap();
        run
    }

    fn known(config: &Config) -> Vec<(String, String, PathBuf)> {
        config
            .known_splits()
            .map(|(game, category, path)| (game.to_owned(), category.to_owned(), path.to_owned()))
            .collect()
    }

    #[track_caller]
    fn save_named_run(config: &mut Config, timer: &SharedTimer, path: PathBuf) {
        document::SplitsSnapshot::capture(timer, |_| Some(document::AttemptTimes::Include))
            .unwrap()
            .save(path, |path, source| config.record_splits_save(path, source))
            .unwrap();
    }

    #[test]
    fn saving_as_files_the_destination_only_under_the_names_written() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("known.lss");
        let other = directory.path().join("other.lss");
        write_named_run(&other, "fixture.other-game", "fixture.other-category");
        let saved = write_named_run(&path, "fixture.game", "fixture.category");
        // Writes are blocked, so nothing reaches the maintainer's configuration.
        let mut config = Config::session_defaults_for_test();
        let mut timer = Timer::new(saved).unwrap();
        config
            .open_splits(&mut timer, other.clone(), Lang::English)
            .unwrap();
        config
            .open_splits(&mut timer, path.clone(), Lang::English)
            .unwrap();

        // The editor renames the run, which is then saved over its own file.
        let mut edited = timer.run().clone();
        edited.set_game_name("fixture.renamed-game");
        edited.set_category_name("fixture.renamed-category");
        document::replace_run(&mut timer, edited, Lang::English).unwrap();
        let timer = timer.into_shared();
        save_named_run(&mut config, &timer, path.clone());

        let renamed = (
            "fixture.renamed-game".to_owned(),
            "fixture.renamed-category".to_owned(),
        );
        assert_eq!(
            known(&config),
            [
                (
                    "fixture.other-game".to_owned(),
                    "fixture.other-category".to_owned(),
                    other.clone()
                ),
                (renamed.0.clone(), renamed.1.clone(), path.clone()),
            ]
        );

        // Saving over another known file replaces that file's entry too.
        save_named_run(&mut config, &timer, other.clone());
        assert_eq!(
            known(&config),
            [
                (renamed.0.clone(), renamed.1.clone(), path),
                (renamed.0, renamed.1, other),
            ]
        );
    }

    #[test]
    fn saving_an_imported_run_as_a_native_file_keeps_both_files_in_history() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("imported.wsplit");
        let saved = directory.path().join("converted.lss");
        let bytes = b"Title=Original category\nFinish,0,10,10\n";
        fs::write(&source, bytes).unwrap();
        let lang = Lang::English;
        let mut config = Config::session_defaults_for_test();
        let mut timer = Timer::new(default_run(lang)).unwrap();
        config
            .open_splits(&mut timer, source.clone(), lang)
            .unwrap();

        // The imported file still contains its original category. Only the
        // native copy contains the edits made before Save As.
        let mut edited = timer.run().clone();
        edited.set_category_name("Edited category");
        timer.set_run(edited).unwrap();
        save_named_run(&mut config, &timer.into_shared(), saved.clone());

        assert_eq!(config.direct_splits_save_path().as_ref(), Some(&saved));
        assert_eq!(
            known(&config),
            [
                (String::new(), "Edited category".into(), saved),
                (String::new(), "Original category".into(), source.clone()),
            ]
        );
        assert_eq!(fs::read(source).unwrap(), bytes);
    }

    #[test]
    fn startup_and_open_require_save_as_for_imported_splits() {
        let directory = tempfile::tempdir().unwrap();
        // The filename looks native. Only parsing the WSplit contents can tell
        // either entry point that Save would overwrite them in another format.
        let path = directory.path().join("imported.lss");
        let bytes = b"Title=fixture.category\nFinish,0,10,10\n";
        fs::write(&path, bytes).unwrap();
        let lang = Lang::English;
        let mut startup = Config::session_defaults_for_test();
        startup.splits.current = Some(SelectedFile::loaded(path.clone(), true));
        let run = startup.parse_run_or_default(lang);

        let mut opened = Config::session_defaults_for_test();
        let mut timer = Timer::new(default_run(lang)).unwrap();
        opened.open_splits(&mut timer, path.clone(), lang).unwrap();
        assert_eq!(run.category_name(), "fixture.category");
        assert_eq!(timer.run().category_name(), run.category_name());
        for config in [&startup, &opened] {
            assert_eq!(config.current_splits(), Some(path.as_path()));
            assert!(config.direct_splits_save_path().is_none());
        }
        assert_eq!(fs::read(path).unwrap(), bytes);
    }

    #[test]
    fn reading_a_file_refiles_it_under_the_names_it_holds() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("known.lss");
        write_named_run(&path, "fixture.game", "fixture.category");
        let filed = vec![(
            "fixture.game".to_owned(),
            "fixture.category".to_owned(),
            path.clone(),
        )];

        // An entry left by unsaved names (as older versions recorded them), or
        // a file renamed elsewhere, is replaced when the file is read: when it
        // is opened, and when it is loaded at startup.
        let stale = format!(
            "splits:\n  current: {path:?}\n  history:\n    fixture.stale-game:\n      fixture.stale-category:\n      - {path:?}\n",
        );

        let mut config: Config = serde_saphyr::from_str(&stale).unwrap();
        config.save_permission = ConfigSavePermission::RecoveryRequired;
        let mut timer = Timer::new(default_run(Lang::English)).unwrap();
        config
            .open_splits(&mut timer, path.clone(), Lang::English)
            .unwrap();
        assert_eq!(known(&config), filed);

        let mut config: Config = serde_saphyr::from_str(&stale).unwrap();
        config.save_permission = ConfigSavePermission::RecoveryRequired;
        let run = config.parse_run_or_default(Lang::English);
        assert_eq!(run.game_name(), "fixture.game");
        assert_eq!(known(&config), filed);
    }

    fn known_layouts(config: &Config) -> Vec<PathBuf> {
        config.known_layouts().map(Path::to_owned).collect()
    }

    #[test]
    fn layouts_are_known_once_read_or_written() {
        let directory = tempfile::tempdir().unwrap();
        let [opened, linked, configured, saved] =
            ["opened", "linked", "configured", "saved"].map(|name| {
                let path = directory.path().join(format!("{name}.ls1l"));
                fs::write(
                    &path,
                    layout_bytes(&Layout::default_layout(Lang::English).settings()),
                )
                .unwrap();
                path
            });
        // Writes are blocked, so nothing reaches the maintainer's configuration.
        let mut config = Config::session_defaults_for_test();
        let mut timer = Timer::new(default_run(Lang::English)).unwrap();

        config.open_layout(Some(&mut timer), &opened).unwrap();
        assert_eq!(known_layouts(&config), slice::from_ref(&opened));
        assert_eq!(config.current_layout(), Some(opened.as_path()));

        // A new layout has no file; the known ones stay known.
        config.new_layout(Some(&mut timer), Lang::English);
        assert_eq!(known_layouts(&config), slice::from_ref(&opened));
        assert_eq!(config.current_layout(), None);

        let settings = Layout::default_layout(Lang::English).settings();
        document::Saved::write_layout(&saved, &settings).unwrap();
        config.record_layout_save(saved.clone(), default_main_window_size());
        assert_eq!(known_layouts(&config), [opened.clone(), saved.clone()]);

        // At startup, the layout the timer loads is known too, whether the
        // splits link it or the configuration names it.
        let mut config = Config::session_defaults_for_test();
        config.general.layout = Some(remembered(configured.clone()));
        let mut run = default_run(Lang::English);
        run.set_linked_layout(Some(LinkedLayout::Path(linked.to_str().unwrap().into())));
        config.parse_layout_or_default(&Timer::new(run).unwrap(), Lang::English);
        assert_eq!(known_layouts(&config), slice::from_ref(&linked));

        let mut config = Config::session_defaults_for_test();
        config.general.layout = Some(remembered(configured.clone()));
        config.parse_layout_or_default(&timer, Lang::English);
        assert_eq!(known_layouts(&config), slice::from_ref(&configured));

        // A configured layout that cannot be read is not known.
        fs::remove_file(&configured).unwrap();
        let mut config = Config::session_defaults_for_test();
        config.general.layout = Some(remembered(configured));
        config.parse_layout_or_default(&timer, Lang::English);
        assert!(known_layouts(&config).is_empty());
    }

    #[test]
    fn restoring_a_linked_layout_writes_only_changes_to_selection_or_history() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("linked.ls1l");
        let lang = Lang::English;
        fs::write(
            &path,
            layout_bytes(&Layout::default_layout(lang).settings()),
        )
        .unwrap();
        let mut run = default_run(lang);
        run.set_linked_layout(Some(LinkedLayout::Path(path.to_str().unwrap().into())));
        let file = Timer::new(run).unwrap();
        let mut run = default_run(lang);
        run.set_linked_layout(Some(LinkedLayout::Default));
        let default = Timer::new(run).unwrap();

        let mut config = Config::session_defaults_for_test();
        // Older preferences can already name the file but lack its history entry.
        config.general.layout = Some(remembered(path.clone()));
        let writes = Rc::new(Cell::new(0));
        config.set_test_writer({
            let writes = writes.clone();
            move |_| writes.set(writes.get() + 1)
        });
        config.parse_layout_or_default(&file, lang);
        assert_eq!(known_layouts(&config), slice::from_ref(&path));
        assert_eq!(writes.get(), 1);

        // Restoring the session's file status must not rewrite identical preferences.
        config.general.layout = Some(remembered(path.clone()));
        config.parse_layout_or_default(&file, lang);
        assert_eq!(config.direct_layout_save_path().as_ref(), Some(&path));
        assert_eq!(writes.get(), 1);

        config.parse_layout_or_default(&default, lang);
        assert!(config.current_layout().is_none());
        assert!(config.direct_layout_save_path().is_none());
        assert_eq!(writes.get(), 2);
        config.parse_layout_or_default(&default, lang);
        assert_eq!(writes.get(), 2);

        config.parse_layout_or_default(&file, lang);
        assert_eq!(config.current_layout(), Some(path.as_path()));
        assert_eq!(known_layouts(&config), slice::from_ref(&path));
        assert_eq!(writes.get(), 3);
    }

    #[test]
    fn settings_write_failure_keeps_session_values_and_allows_a_real_retry() {
        fn settings(lang: Lang) -> SettingsPreferences {
            SettingsPreferences {
                hotkeys: HotkeyConfig {
                    split: None,
                    ..HotkeyConfig::default()
                },
                lang: Some(lang),
                theme: ThemePreference::Light,
                always_on_top: true,
                save_on_reset: true,
                hardware_acceleration: false,
                speedrun_com: false,
                the_run: TheRunSettings {
                    upload_key: "fixture.private-upload-key".into(),
                    live_tracking: false,
                    stats_uploading: true,
                },
            }
        }

        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("config.yml");

        for &lang in SUPPORTED_LANGUAGES {
            // An existing directory at the file path forces an actual write
            // failure on every platform, without relying on ACLs or a user file.
            fs::create_dir(&path).unwrap();
            let mut config = Config::default();
            let error = config
                .apply_settings_to_path(settings(lang), &path, lang)
                .unwrap_err();
            let description = error.to_string();
            assert!(description.contains(&path.display().to_string()));
            assert!(!description.contains("fixture.private-upload-key"));

            assert_eq!(
                get_locale_opt(config.selected_language()),
                Some(locale(lang))
            );

            assert_eq!(config.selected_theme(), ThemePreference::Light);
            assert!(config.always_on_top() && config.save_on_reset());
            assert!(!config.hardware_acceleration());
            assert!(!config.speedrun_com_enabled());
            assert!(config.hotkeys().split.is_none());
            assert!(config.the_run_settings() == settings(lang).the_run);

            // Repair the same destination and retry the same session values.
            fs::remove_dir(&path).unwrap();
            config
                .apply_settings_to_path(settings(lang), &path, lang)
                .unwrap();
            let persisted: Config = serde_saphyr::from_slice(&fs::read(&path).unwrap()).unwrap();

            assert_eq!(
                get_locale_opt(persisted.selected_language()),
                Some(locale(lang))
            );

            assert_eq!(persisted.selected_theme(), ThemePreference::Light);
            assert!(persisted.always_on_top() && persisted.save_on_reset());
            assert!(!persisted.hardware_acceleration());
            assert!(!persisted.speedrun_com_enabled());
            assert!(persisted.hotkeys().split.is_none());
            assert!(persisted.the_run_settings() == settings(lang).the_run);
            fs::remove_file(&path).unwrap();
        }
    }

    #[test]
    fn startup_rejects_a_parsed_run_without_segments_before_constructing_the_timer() {
        use livesplit_core::run::saver;
        use std::fs;

        let mut xml = String::new();
        saver::livesplit::save_run(&Run::new(), &mut xml).unwrap();
        let file = tempfile::NamedTempFile::new().unwrap();
        fs::write(file.path(), xml).unwrap();

        let mut config = Config::default();
        config.splits.current = Some(SelectedFile::loaded(file.path().to_owned(), true));
        let run = config.parse_run_or_default(Lang::English);
        assert!(!run.is_empty() && config.direct_splits_save_path().is_none());
        assert!(Timer::new(run).is_ok());
    }

    #[test]
    fn startup_defaults_do_not_claim_unavailable_files_or_their_timer_preferences() {
        let directory = tempfile::tempdir().unwrap();
        let splits = directory.path().join("known.lss");
        let layout = directory.path().join("known.ls1l");
        let prefs = directory.path().join("config.yml");
        let lang = Lang::English;
        write_named_run(&splits, "Game", "Category");
        let layout_bytes = layout_bytes(&Layout::default_layout(lang).settings());
        fs::write(&layout, &layout_bytes).unwrap();
        let mut config = Config::default();
        let mut timer = Timer::new(default_run(lang)).unwrap();
        config
            .open_splits(&mut timer, splits.clone(), lang)
            .unwrap();
        config.open_layout(None, &layout).unwrap();
        let comparison = timer.run().comparisons().nth(1).unwrap().to_owned();
        assert!(config.set_comparison(comparison.clone()));
        assert!(config.set_timing_method(TimingMethod::GameTime));
        config.write_config(&prefs).unwrap();

        fs::remove_file(&splits).unwrap();
        fs::write(&layout, b"invalid layout").unwrap();
        let (mut config, warning) = Config::load_from_path(&prefs);
        assert!(warning.is_none());
        let mut fallback = Timer::new(config.parse_run_or_default(lang)).unwrap();
        let default_comparison = fallback.current_comparison().to_owned();
        config.configure_timer(&mut fallback);
        config.parse_layout_or_default(&fallback, lang);
        assert_eq!(fallback.current_timing_method(), TimingMethod::RealTime);
        assert_eq!(fallback.current_comparison(), default_comparison);
        assert!(config.current_splits_path().is_none());
        assert!(config.current_layout_path().is_none());
        assert!(!config.set_comparison(default_comparison));
        assert!(!config.set_timing_method(TimingMethod::RealTime));

        // Even an unrelated preference write must keep both retry paths and
        // the original file's settings. Repair the files before the next boot.
        config.set_main_window_size(LogicalSize::new(400.0, 500.0));
        config.write_config(&prefs).unwrap();
        write_named_run(&splits, "Recovered", "Category");
        fs::write(&layout, layout_bytes).unwrap();
        let (mut config, warning) = Config::load_from_path(&prefs);
        assert!(warning.is_none());
        let mut restored = Timer::new(config.parse_run_or_default(lang)).unwrap();
        config.configure_timer(&mut restored);
        config.parse_layout_or_default(&restored, lang);
        assert_eq!(restored.run().game_name(), "Recovered");
        assert_eq!(restored.current_comparison(), comparison);
        assert_eq!(restored.current_timing_method(), TimingMethod::GameTime);
        assert_eq!(config.direct_splits_save_path(), Some(splits));
        assert_eq!(config.direct_layout_save_path(), Some(layout));
    }

    #[test]
    fn unavailable_startup_files_use_localized_defaults_without_overwrite_permission() {
        let directory = tempfile::tempdir().unwrap();
        let invalid = directory.path().join("invalid.data");
        let missing = directory.path().join("missing.data");
        let invalid_content = b"fixture.invalid.splits.and.layout";
        fs::write(&invalid, invalid_content).unwrap();

        for &lang in SUPPORTED_LANGUAGES {
            for path in [&invalid, &missing] {
                let mut config = Config::default();
                config.splits.current = Some(SelectedFile::loaded(path.clone(), true));
                config.general.layout = Some(SelectedFile::loaded(path.clone(), true));
                let run = config.parse_run_or_default(lang);
                assert_eq!(run.segment(0).name(), resolve(Label::Time, lang));
                let timer = Timer::new(run).unwrap();
                let layout = config.parse_layout_or_default(&timer, lang);
                let mut actual = Vec::new();
                layout.settings().write_json(&mut actual).unwrap();
                let mut expected = Vec::new();
                Layout::default_layout(lang)
                    .settings()
                    .write_json(&mut expected)
                    .unwrap();
                assert_eq!(actual, expected);
                assert!(config.direct_splits_save_path().is_none());
                assert!(config.direct_layout_save_path().is_none());
            }
        }

        assert_eq!(fs::read(&invalid).unwrap(), invalid_content);
        assert!(!missing.exists());
    }

    fn config_with_other_language(lang: Lang) -> Config {
        // A deliberately different saved selection detects accidental ambient
        // or configuration lookups in operations that require a resolved input.
        let saved = if locale(lang) == locale(Lang::German) {
            Lang::Japanese
        } else {
            Lang::German
        };
        Config {
            general: General {
                lang: Some(locale(saved).to_owned()),
                ..General::default()
            },
            ..Config::default()
        }
    }

    #[test]
    fn default_run_uses_explicit_language_and_requires_save_as() {
        for &lang in SUPPORTED_LANGUAGES {
            let mut config = config_with_other_language(lang);
            let run = config.parse_run_or_default(lang);

            assert_eq!(run.len(), 1);
            assert_eq!(run.segment(0).name(), resolve(Label::Time, lang));
            assert!(config.direct_splits_save_path().is_none());
        }
    }

    #[test]
    fn default_layout_uses_explicit_language_without_changing_saved_selection() -> ConfigResult<()>
    {
        for &lang in SUPPORTED_LANGUAGES {
            let mut config = config_with_other_language(lang);
            let saved_selection = config.general.lang.clone();
            let timer = Timer::new(default_run(lang))
                .expect("the default fixture contains a valid single-segment run");
            let layout = config.parse_layout_or_default(&timer, lang);
            let mut actual = Vec::new();
            layout.settings().write_json(&mut actual)?;
            let mut expected = Vec::new();
            Layout::default_layout(lang)
                .settings()
                .write_json(&mut expected)?;

            assert_eq!(actual, expected);
            assert_eq!(config.general.lang, saved_selection);
        }

        Ok(())
    }
}
