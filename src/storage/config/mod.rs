//! Owns persisted preferences, document history and startup timer integration.
//!
//! Live UI preferences and automatic-language observation belong to callers. Pass
//! the resolved persisted language to operations that create defaults; an
//! uncommitted settings preview must not change those results. Write failures are
//! returned as [`WriteError`], which callers localize when they show it. Shared access is
//! UI-thread confined, and callbacks must not reenter the same configuration borrow.
//! Loaded layouts need at least one component before their path or save permission
//! can be published; startup recovery and explicit-open rejection stay distinct.
//! Failed preference loads protect the original file from every write for the
//! session; recovery is re-evaluated only on the next application launch.

pub mod appearance;
mod documents;
#[cfg(test)]
mod tests;
pub mod the_run;

use crate::{
    localization,
    storage::{
        config::{appearance::ThemePreference, the_run::TheRunSettings},
        documents as document, project_dirs,
        replacement::{self as file_replacement, Contents},
    },
};
use livesplit_core::{HotkeyConfig, Lang, Run, Timer, TimingMethod};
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

/// Everything the Settings window edits: what it opens with, and what one
/// explicit Apply hands back, including the hotkey bindings. Values become active for the session even if their disk write fails; callers
/// must report that failure and let the user retry instead of implying persistence.
#[derive(Clone)]
pub struct SettingsPreferences {
    pub hotkeys: HotkeyConfig,
    pub lang: Option<Lang>,
    pub theme: ThemePreference,
    pub always_on_top: bool,
    pub save_on_reset: bool,
    pub ignore_mouse_while_running: bool,
    pub hardware_acceleration: bool,
    pub speedrun_com: bool,
    pub the_run: TheRunSettings,
}

#[cfg(test)]
type TestPreferenceWriter = Box<dyn Fn(&Config)>;

#[derive(Default, Deserialize, Serialize)]
pub struct Config {
    version: FormatVersion,
    settings: Settings,
    hotkeys: HotkeyConfig,
    integrations: Integrations,
    window_size: WindowSize,
    splits: Splits,
    layouts: Layouts,
    #[cfg(test)]
    #[serde(skip)]
    test_writer: Option<TestPreferenceWriter>,
    #[serde(skip)]
    save_permission: ConfigSavePermission,
}

/// Only the current schema can reach the writable session. A newer build's file
/// takes the same recovery path as any unreadable configuration.
#[derive(Clone, Copy, Default, Deserialize, Serialize)]
#[serde(try_from = "u32", into = "u32")]
struct FormatVersion;

const CONFIG_VERSION: u32 = 1;

impl TryFrom<u32> for FormatVersion {
    type Error = &'static str;

    fn try_from(version: u32) -> Result<Self, Self::Error> {
        match version {
            CONFIG_VERSION => Ok(Self),
            _ => Err("unsupported configuration version"),
        }
    }
}

impl From<FormatVersion> for u32 {
    fn from(_: FormatVersion) -> Self {
        CONFIG_VERSION
    }
}

/// A failed load must not authorize later automatic writes of fallback values.
/// Keep this session-only: a repaired file is parsed afresh on the next launch.
#[derive(Default, PartialEq)]
enum ConfigSavePermission {
    #[default]
    Writable,
    RecoveryRequired,
}

/// Why preferences could not be written to `path`. The display text is a
/// diagnostic without the path, which callers print next to it; Settings maps
/// each kind to localized text before showing it to the user.
#[derive(Debug)]
pub enum WriteError {
    /// The configuration failed to load at startup. This session's values came
    /// from defaults and must not replace the file.
    RecoveryRequired {
        path: PathBuf,
    },
    Io {
        path: PathBuf,
        source: io::Error,
    },
}

impl fmt::Display for WriteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::RecoveryRequired { .. } => {
                f.write_str("configuration recovery is required before saving")
            }
            Self::Io { source, .. } => source.fmt(f),
        }
    }
}

impl Error for WriteError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::RecoveryRequired { .. } => None,
            Self::Io { source, .. } => Some(source),
        }
    }
}

/// Preferences remember the path to retry on launch. Only a successful read
/// or save associates the displayed document with that path. Store the path
/// as a string on disk and derive access anew each session.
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
        read: impl FnOnce(&Path) -> Result<(T, bool), document::OpenError>,
    ) -> Result<T, document::OpenError> {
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
struct Splits {
    current: Option<SelectedFile>,
    /// A file keeps its identity even if a save changes its game or category.
    history: BTreeMap<PathBuf, SplitsEntry>,
}

#[derive(Default, Deserialize, Serialize)]
struct SplitsEntry {
    game: String,
    category: String,
    timing_method: Option<TimingMethod>,
    comparison: Option<String>,
}

impl Splits {
    /// Refresh menu labels only from a successfully read or written run.
    /// Updating the same record preserves its remembered timer settings.
    fn file_current(&mut self, run: &Run) {
        let Some(path) = self.current.as_ref().and_then(SelectedFile::active_path) else {
            return;
        };

        let entry = self.history.entry(path.to_owned()).or_default();
        run.game_name().clone_into(&mut entry.game);
        entry.category = run.extended_category_name(false, false, true).to_string();
    }

    fn current_state(&self) -> Option<&SplitsEntry> {
        self.history.get(self.current.as_ref()?.active_path()?)
    }

    fn current_state_mut(&mut self) -> Option<&mut SplitsEntry> {
        self.history.get_mut(self.current.as_ref()?.active_path()?)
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

#[derive(Deserialize, Serialize)]
struct Settings {
    language: Option<String>,
    theme: ThemePreference,
    hardware_acceleration: bool,
    always_on_top: bool,
    save_on_reset: bool,
    ignore_mouse_while_running: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: None,
            theme: ThemePreference::Automatic,
            hardware_acceleration: true,
            always_on_top: false,
            save_on_reset: false,
            ignore_mouse_while_running: false,
        }
    }
}

#[derive(Deserialize, Serialize)]
struct Integrations {
    speedrun_com: bool,
    the_run_gg: TheRunSettings,
}

impl Default for Integrations {
    fn default() -> Self {
        Self {
            speedrun_com: true,
            the_run_gg: TheRunSettings::default(),
        }
    }
}

#[derive(Default, Deserialize, Serialize)]
struct Layouts {
    current: Option<SelectedFile>,
    history: BTreeSet<PathBuf>,
}

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize)]
struct WindowSize {
    width: f64,
    height: f64,
}

impl Default for WindowSize {
    fn default() -> Self {
        // Initial logical size of a newly created timer window, before its
        // user-selected dimensions have been saved.
        Self::DEFAULT
    }
}

impl WindowSize {
    const DEFAULT: Self = Self::new(300.0, 500.0);

    const fn new(width: f64, height: f64) -> Self {
        Self { width, height }
    }

    fn logical_size(self) -> LogicalSize<f64> {
        LogicalSize::new(self.width, self.height)
    }
}

impl Layouts {
    /// Make `path` the current layout, read from or written to that file, and
    /// remember it. Return whether the stored selection or history changed.
    /// Direct-save eligibility is derived from the file on each load.
    fn set_layout(&mut self, path: PathBuf, can_save: bool) -> bool {
        let selection_changed = match &mut self.current {
            Some(selected) if selected.path == path => {
                selected.status = FileStatus::loaded(can_save);
                false
            }
            selection => {
                *selection = Some(SelectedFile::loaded(path.clone(), can_save));
                true
            }
        };

        // A successful open records the path even if it was already selected.
        self.history.insert(path) || selection_changed
    }

    /// Select the built-in layout and report whether this cleared a stored path.
    fn clear_layout(&mut self) -> bool {
        self.current.take().is_some()
    }
}

impl Config {
    /// Load preferences without rewriting them. Failed loads use session defaults
    /// and return the protected path for an owned, nonfatal startup warning.
    pub fn load() -> (Self, Option<PathBuf>) {
        Self::load_from_path(&config_path())
    }

    pub fn main_window_size(&self) -> LogicalSize<f64> {
        self.window_size.logical_size()
    }

    pub fn set_main_window_size(&mut self, size: LogicalSize<f64>) -> bool {
        // JSON writes non-finite floats as null. A failed layout measurement
        // must not make the entire preferences file unreadable on restart.
        if !size.width.is_finite() || !size.height.is_finite() {
            return false;
        }

        let next_size = WindowSize::new(size.width, size.height);

        if self.window_size == next_size {
            return false;
        }

        self.window_size = next_size;
        true
    }

    pub fn selected_language(&self) -> Option<Lang> {
        localization::from_locale_opt(self.settings.language.as_deref())
    }

    pub fn selected_theme(&self) -> ThemePreference {
        self.settings.theme
    }

    pub fn hardware_acceleration(&self) -> bool {
        self.settings.hardware_acceleration
    }

    pub const fn always_on_top(&self) -> bool {
        self.settings.always_on_top
    }

    pub const fn save_on_reset(&self) -> bool {
        self.settings.save_on_reset
    }

    /// Whether the timer window ignores mouse input while the timer is running.
    ///
    /// This is an application window preference rather than a layout document
    /// property: livesplit-core owns layout serialization and has no equivalent
    /// field, so keeping it in the global configuration preserves compatibility
    /// with both our layout files and layouts imported from LiveSplit.
    pub const fn ignore_mouse_while_running(&self) -> bool {
        self.settings.ignore_mouse_while_running
    }

    /// Whether the application may request speedrun.com metadata.
    pub fn speedrun_com_enabled(&self) -> bool {
        self.integrations.speedrun_com
    }

    pub fn the_run_settings(&self) -> TheRunSettings {
        self.integrations.the_run_gg.clone()
    }

    /// The preferences Settings opens with, read in one go so the window
    /// starts from a single consistent snapshot.
    pub fn settings_preferences(&self) -> SettingsPreferences {
        SettingsPreferences {
            hotkeys: self.hotkeys(),
            lang: self.selected_language(),
            theme: self.selected_theme(),
            always_on_top: self.always_on_top(),
            save_on_reset: self.save_on_reset(),
            ignore_mouse_while_running: self.ignore_mouse_while_running(),
            hardware_acceleration: self.hardware_acceleration(),
            speedrun_com: self.speedrun_com_enabled(),
            the_run: self.the_run_settings(),
        }
    }

    pub fn set_the_run_settings(&mut self, settings: TheRunSettings) {
        self.integrations.the_run_gg = settings;
    }

    pub fn configure_timer(&self, timer: &mut Timer) {
        self.splits.apply_current_state(timer);
    }

    pub const fn hotkeys(&self) -> HotkeyConfig {
        self.hotkeys
    }

    /// Apply values for this session and return the actual persistence outcome.
    /// A failed write keeps these values alongside any applied native hotkeys.
    /// Bindings are also saved when hooks remain unavailable, for a later session.
    /// Rolling back only configuration would leave a working hook inconsistent.
    /// Failed startup loads require restart.
    pub fn apply_settings(&mut self, settings: SettingsPreferences) -> Result<(), WriteError> {
        self.apply_settings_to_path(settings, &config_path())
    }

    fn apply_settings_to_path(
        &mut self,
        settings: SettingsPreferences,
        path: &Path,
    ) -> Result<(), WriteError> {
        self.hotkeys = settings.hotkeys;
        self.settings.language = localization::get_locale_opt(settings.lang).map(str::to_owned);
        self.settings.theme = settings.theme;
        self.settings.always_on_top = settings.always_on_top;
        self.settings.save_on_reset = settings.save_on_reset;
        self.settings.ignore_mouse_while_running = settings.ignore_mouse_while_running;
        self.settings.hardware_acceleration = settings.hardware_acceleration;
        self.integrations.speedrun_com = settings.speedrun_com;
        self.set_the_run_settings(settings.the_run);
        self.write_config(path)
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

        match serde_json::from_slice(&buf) {
            Ok(config) => (config, None),
            Err(error) => {
                // Type errors can echo a private upload key. Report only the
                // location, then protect the original file for the session.
                diagnostics::report(format_args!(
                    "Cannot parse configuration {} at line {}, column {}; using session defaults without saving",
                    path.display(),
                    error.line(),
                    error.column()
                ));
                Self::recovery_defaults(path)
            }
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

    /// Build a windowless UI fixture without coupling its setup to the on-disk schema.
    #[cfg(test)]
    pub fn with_ui_preferences(lang: Option<Lang>, theme: ThemePreference) -> Self {
        Self {
            settings: Settings {
                language: localization::get_locale_opt(lang).map(str::to_owned),
                theme,
                ..Settings::default()
            },
            ..Self::session_defaults_for_test()
        }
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

    fn write_config(&self, path: &Path) -> Result<(), WriteError> {
        // This guard belongs at the final shared write boundary, not just in
        // load(): resizes, file workflows and Settings all persist preferences.
        // Do not re-enable writes if the file becomes readable or is moved in
        // this session: these values still came from defaults, not that file.
        if self.save_permission == ConfigSavePermission::RecoveryRequired {
            return Err(WriteError::RecoveryRequired {
                path: path.to_owned(),
            });
        }

        let write = || {
            let parent = path
                .parent()
                .ok_or_else(|| io::Error::other("configuration path has no parent"))?;
            create_dir_all(parent)?;
            file_replacement::write(path, Contents::Preferences, |file| {
                let mut writer = io::BufWriter::new(file);
                serde_json::to_writer_pretty(&mut writer, self)?;
                writer.write_all(b"\n")?;
                writer.flush()
            })?;
            Ok(())
        };

        write().map_err(|source| WriteError::Io {
            path: path.to_owned(),
            source,
        })
    }
}

fn config_path() -> PathBuf {
    project_dirs()
        .map(|dirs| dirs.data_local_dir().join("config.json"))
        .unwrap_or_else(|| PathBuf::from("config.json"))
}
