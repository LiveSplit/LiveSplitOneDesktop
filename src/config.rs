use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    error::Error,
    fs::{self, create_dir_all},
    io::Cursor,
    path::{Path, PathBuf},
    rc::Rc,
};

use directories::ProjectDirs;
use livesplit_core::{
    HotkeyConfig, HotkeySystem, Lang, Layout, Run, Segment, Timer, TimingMethod,
    auto_splitting::settings::{
        List as AutoSplitterSettingsList, Map as AutoSplitterSettingsMap,
        Value as AutoSplitterSettingValue,
    },
    event,
    layout::{self, LayoutSettings},
    run::{
        LinkedLayout,
        parser::{TimerKind, composite},
        saver::livesplit::save_timer,
    },
};
use livesplit_gui::winit::dpi::LogicalSize;
use serde::{Deserialize, Serialize};

use crate::{appearance::ThemePreference, constants, localization};

// SharedConfig keeps the existing shared ownership model, but it stops the rest
// of the app from depending on RefCell's borrow API directly. That keeps the
// mutation boundary explicit at call sites, which is enough to remove the
// FIXME without forcing a larger ownership rewrite through the window layer.
#[derive(Clone)]
pub struct SharedConfig(Rc<RefCell<Config>>);

impl SharedConfig {
    pub fn load() -> Self {
        Self(Rc::new(RefCell::new(Config::load())))
    }

    pub fn read<R>(&self, f: impl FnOnce(&Config) -> R) -> R {
        f(&self.0.borrow())
    }

    pub fn update<R>(&self, f: impl FnOnce(&mut Config) -> R) -> R {
        f(&mut self.0.borrow_mut())
    }
}

type ConfigResult<T> = Result<T, Box<dyn Error>>;

#[derive(Default, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub struct Config {
    #[serde(default)]
    splits: Splits,
    #[serde(default)]
    general: General,
    #[serde(default)]
    hotkeys: HotkeyConfig,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
struct Splits {
    current: Option<PathBuf>,
    #[serde(skip)]
    can_save: bool,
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
    auto_splitter_path: Option<PathBuf>,
    auto_splitter_settings: Option<StoredAutoSplitterSettingsMap>,
}

#[derive(Clone, Default, Deserialize, Serialize, PartialEq)]
#[serde(transparent)]
struct StoredAutoSplitterSettingsMap(BTreeMap<String, StoredAutoSplitterSettingValue>);

impl StoredAutoSplitterSettingsMap {
    fn from_runtime(map: &AutoSplitterSettingsMap) -> Self {
        Self(
            map.iter()
                .map(|(key, value)| {
                    (
                        key.to_owned(),
                        StoredAutoSplitterSettingValue::from_runtime(value),
                    )
                })
                .collect(),
        )
    }

    fn to_runtime(&self) -> AutoSplitterSettingsMap {
        let mut map = AutoSplitterSettingsMap::new();
        for (key, value) in &self.0 {
            map.insert(key.clone().into(), value.to_runtime());
        }
        map
    }
}

#[derive(Clone, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "kebab-case")]
enum StoredAutoSplitterSettingValue {
    Map(StoredAutoSplitterSettingsMap),
    List(Vec<StoredAutoSplitterSettingValue>),
    Bool(bool),
    I64(i64),
    F64(f64),
    String(String),
}

impl StoredAutoSplitterSettingValue {
    fn from_runtime(value: &AutoSplitterSettingValue) -> Self {
        match value {
            AutoSplitterSettingValue::Map(map) => {
                Self::Map(StoredAutoSplitterSettingsMap::from_runtime(map))
            }
            AutoSplitterSettingValue::List(list) => Self::List(
                list.iter()
                    .map(StoredAutoSplitterSettingValue::from_runtime)
                    .collect(),
            ),
            AutoSplitterSettingValue::Bool(value) => Self::Bool(*value),
            AutoSplitterSettingValue::I64(value) => Self::I64(*value),
            AutoSplitterSettingValue::F64(value) => Self::F64(*value),
            AutoSplitterSettingValue::String(value) => Self::String(value.to_string()),
            _ => Self::String(format!("{value:?}")),
        }
    }

    fn to_runtime(&self) -> AutoSplitterSettingValue {
        match self {
            Self::Map(map) => AutoSplitterSettingValue::Map(map.to_runtime()),
            Self::List(list) => {
                let mut runtime_list = AutoSplitterSettingsList::new();
                for value in list {
                    runtime_list.push(value.to_runtime());
                }
                AutoSplitterSettingValue::List(runtime_list)
            }
            Self::Bool(value) => AutoSplitterSettingValue::Bool(*value),
            Self::I64(value) => AutoSplitterSettingValue::I64(*value),
            Self::F64(value) => AutoSplitterSettingValue::F64(*value),
            Self::String(value) => AutoSplitterSettingValue::String(value.clone().into()),
        }
    }
}

fn stored_auto_splitter_settings(
    map: Option<AutoSplitterSettingsMap>,
) -> Option<StoredAutoSplitterSettingsMap> {
    map.filter(|map| !map.is_empty())
        .map(|map| StoredAutoSplitterSettingsMap::from_runtime(&map))
}

impl Splits {
    fn add_to_history(&mut self, run: &Run) {
        if let Some(current) = &self.current {
            self.history
                .entry(run.game_name().to_owned())
                .or_default()
                .entry(run.extended_category_name(false, false, true).to_string())
                .or_default()
                .insert(current.clone());
        }
    }

    fn remove_from_history(&mut self) {
        let Some(current) = &self.current else {
            return;
        };

        for categories in self.history.values_mut() {
            for paths in categories.values_mut() {
                paths.remove(current);
            }
            categories.retain(|_, paths| !paths.is_empty());
        }
        self.history.retain(|_, categories| !categories.is_empty());
    }

    fn current_state(&self) -> Option<&RememberedSplitsState> {
        let current = self.current.as_ref()?;
        self.remembered.get(current)
    }

    fn current_state_mut(&mut self) -> Option<&mut RememberedSplitsState> {
        let current = self.current.clone()?;
        Some(self.remembered.entry(current).or_default())
    }

    fn capture_current_state(
        &mut self,
        timer: &Timer,
        auto_splitter_path: Option<PathBuf>,
        auto_splitter_settings: Option<AutoSplitterSettingsMap>,
    ) {
        let Some(state) = self.current_state_mut() else {
            return;
        };

        state.timing_method = Some(timer.current_timing_method());
        state.comparison = Some(timer.current_comparison().to_owned());
        state.auto_splitter_path = auto_splitter_path;
        state.auto_splitter_settings = stored_auto_splitter_settings(auto_splitter_settings);
    }

    fn apply_current_state(&self, timer: &mut Timer) {
        let Some(state) = self.current_state() else {
            return;
        };

        if let Some(timing_method) = state.timing_method {
            timer.set_current_timing_method(timing_method);
        }
        if let Some(comparison) = &state.comparison {
            let _ = timer.set_current_comparison(comparison.as_str());
        }
    }
}

#[derive(Default, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
struct General {
    layout: Option<PathBuf>,
    #[serde(skip)]
    can_save_layout: bool,
    lang: Option<String>,
    theme: Option<ThemePreference>,
    #[serde(default)]
    always_on_top: bool,
    #[serde(default)]
    save_on_reset: bool,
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

fn default_main_window_size() -> LogicalSize<f64> {
    LogicalSize::new(constants::WIDTH as f64, constants::HEIGHT as f64)
}

impl Config {
    pub fn load() -> Self {
        let cfg = Self::parse().unwrap_or_default();
        cfg.save_config();
        cfg
    }

    pub fn parse_run_or_default(&mut self) -> Run {
        match self.parse_run() {
            Some((run, can_save)) => {
                self.splits.can_save = can_save;
                run
            }
            None => {
                self.splits.can_save = false;
                default_run()
            }
        }
    }

    pub fn parse_layout_or_default(&mut self, timer: &Timer) -> Layout {
        self.parse_layout(timer)
            .unwrap_or_else(|| Layout::default_layout(self.effective_language()))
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

    pub const fn always_on_top(&self) -> bool {
        self.general.always_on_top
    }

    pub const fn save_on_reset(&self) -> bool {
        self.general.save_on_reset
    }

    pub fn effective_language(&self) -> Lang {
        localization::or_auto_lang(self.selected_language())
    }

    pub fn configure_timer(&self, timer: &mut Timer) {
        self.splits.apply_current_state(timer);
    }

    pub fn configure_hotkeys<E>(&self, command_sink: E) -> HotkeySystem<E>
    where
        E: event::CommandSink + Clone + Send + 'static,
    {
        HotkeySystem::with_config(command_sink, self.hotkeys)
            .expect("configured hotkeys should initialize")
    }

    pub const fn hotkeys(&self) -> HotkeyConfig {
        self.hotkeys
    }

    pub fn apply_settings(
        &mut self,
        hotkeys: HotkeyConfig,
        lang: Option<Lang>,
        theme: ThemePreference,
        always_on_top: bool,
        save_on_reset: bool,
    ) {
        self.hotkeys = hotkeys;
        self.general.lang = localization::get_locale_opt(lang).map(str::to_owned);
        self.general.theme = (theme != ThemePreference::Automatic).then_some(theme);
        self.general.always_on_top = always_on_top;
        self.general.save_on_reset = save_on_reset;
        self.save_config();
    }

    pub fn new_splits(&mut self, timer: &mut Timer) {
        timer
            .set_run(default_run())
            .expect("default run should be valid for timing");
        self.splits.can_save = false;
        self.splits.current = None;
        self.save_config();
    }

    pub fn replace_run(&mut self, timer: &mut Timer, run: Run) -> ConfigResult<()> {
        self.splits.remove_from_history();
        timer
            .set_run(run)
            .map_err(|_| std::io::Error::other("the splits don't contain a single segment"))?;
        self.splits.add_to_history(timer.run());
        self.save_config();
        Ok(())
    }

    pub fn new_layout(&mut self, timer: Option<&mut Timer>) -> Layout {
        self.general.can_save_layout = false;
        self.general.layout = None;

        if let Some(timer) = timer {
            timer.layout_path_changed(None::<&str>);
        }

        self.save_config();
        Layout::default_layout(self.effective_language())
    }

    pub fn open_splits(
        &mut self,
        timer: &mut Timer,
        path: PathBuf,
    ) -> ConfigResult<Option<Layout>> {
        let file = fs::read(&path)?;
        let run = composite::parse(&file, Some(&path))?;
        timer
            .set_run(run.run)
            .map_err(|_| std::io::Error::other("the splits don't contain a single segment"))?;

        self.splits.can_save = run.kind == TimerKind::LiveSplit;
        self.splits.current = Some(path);
        self.splits.apply_current_state(timer);
        self.splits.add_to_history(timer.run());
        self.save_config();

        let layout = if let Some(linked_layout) = timer.run().linked_layout() {
            match linked_layout {
                LinkedLayout::Default => Some(self.new_layout(None)),
                LinkedLayout::Path(path) => self.open_layout(None, Path::new(path)).ok(),
            }
        } else {
            None
        };

        Ok(layout)
    }

    pub fn open_layout(&mut self, timer: Option<&mut Timer>, path: &Path) -> ConfigResult<Layout> {
        let (layout, can_save) = Self::parse_layout_with_path(path)?;
        self.general.can_save_layout = can_save;
        self.general.layout = Some(path.into());

        if let Some(timer) = timer {
            timer.layout_path_changed(path.to_str());
        }

        self.save_config();
        Ok(layout)
    }

    pub fn can_directly_save_splits(&self) -> bool {
        self.splits.current.is_some() && self.splits.can_save
    }

    pub fn save_splits(
        &mut self,
        timer: &mut Timer,
        auto_splitter_path: Option<PathBuf>,
        auto_splitter_settings: Option<AutoSplitterSettingsMap>,
    ) -> ConfigResult<()> {
        if let Some(path) = &self.splits.current {
            let mut buffer = String::new();
            save_timer(timer, &mut buffer)?;
            fs::write(path, buffer)?;
            timer.mark_as_unmodified();
            self.splits.remove_from_history();
            self.splits
                .capture_current_state(timer, auto_splitter_path, auto_splitter_settings);
            self.splits.add_to_history(timer.run());
            self.save_config();
        }

        Ok(())
    }

    pub fn save_splits_as(
        &mut self,
        timer: &mut Timer,
        path: PathBuf,
        auto_splitter_path: Option<PathBuf>,
        auto_splitter_settings: Option<AutoSplitterSettingsMap>,
    ) -> ConfigResult<()> {
        let mut buffer = String::new();
        save_timer(timer, &mut buffer)?;
        fs::write(&path, buffer)?;
        timer.mark_as_unmodified();

        if !self.splits.can_save {
            self.splits.remove_from_history();
        }

        self.splits.can_save = true;
        self.splits.current = Some(path);
        self.splits
            .capture_current_state(timer, auto_splitter_path, auto_splitter_settings);
        self.splits.add_to_history(timer.run());
        self.save_config();
        Ok(())
    }

    pub fn can_directly_save_layout(&self) -> bool {
        self.general.layout.is_some() && self.general.can_save_layout
    }

    pub fn save_layout(
        &mut self,
        settings: LayoutSettings,
        window_size: LogicalSize<f64>,
    ) -> ConfigResult<()> {
        if let Some(path) = &self.general.layout {
            let mut buffer = Vec::new();
            settings.write_json(&mut buffer)?;
            fs::write(path, buffer)?;
        }
        self.general.window_size = Some(WindowSize::new(window_size.width, window_size.height));
        self.save_config();

        Ok(())
    }

    pub fn save_layout_as(
        &mut self,
        timer: &mut Timer,
        settings: LayoutSettings,
        window_size: LogicalSize<f64>,
        path: PathBuf,
    ) -> ConfigResult<()> {
        let mut buffer = Vec::new();
        settings.write_json(&mut buffer)?;
        fs::write(&path, buffer)?;
        timer.layout_path_changed(path.to_str());

        self.general.can_save_layout = true;
        self.general.layout = Some(path);
        self.general.window_size = Some(WindowSize::new(window_size.width, window_size.height));
        self.save_config();
        Ok(())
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

    pub fn current_auto_splitter_path(&self) -> Option<PathBuf> {
        self.splits
            .current_state()
            .and_then(|state| state.auto_splitter_path.clone())
    }

    pub fn current_splits_path(&self) -> Option<PathBuf> {
        self.splits.current.clone()
    }

    pub fn current_layout_path(&self) -> Option<PathBuf> {
        self.general.layout.clone()
    }

    pub fn current_auto_splitter_settings_map(&self) -> Option<AutoSplitterSettingsMap> {
        self.splits
            .current_state()
            .and_then(|state| state.auto_splitter_settings.as_ref())
            .map(StoredAutoSplitterSettingsMap::to_runtime)
    }

    pub fn set_auto_splitter_path(&mut self, auto_splitter_path: Option<PathBuf>) -> bool {
        let Some(state) = self.splits.current_state_mut() else {
            return false;
        };
        if state.auto_splitter_path == auto_splitter_path {
            return false;
        }

        state.auto_splitter_path = auto_splitter_path;
        true
    }

    pub fn set_auto_splitter_settings_map(
        &mut self,
        auto_splitter_settings: Option<AutoSplitterSettingsMap>,
    ) -> bool {
        let Some(state) = self.splits.current_state_mut() else {
            return false;
        };

        let next_settings = stored_auto_splitter_settings(auto_splitter_settings);
        if state.auto_splitter_settings == next_settings {
            return false;
        }

        state.auto_splitter_settings = next_settings;
        true
    }

    pub fn persist(&self) {
        self.save_config();
    }

    fn parse() -> Option<Self> {
        let buf = fs::read(config_path()).ok()?;
        serde_yaml::from_slice(&buf).ok()
    }

    fn save_config(&self) -> Option<()> {
        create_dir_all(config_path().parent()?).ok()?;
        let buf = serde_yaml::to_string(self).ok()?;
        fs::write(config_path(), buf).ok()
    }

    fn parse_run(&self) -> Option<(Run, bool)> {
        Self::parse_run_from_path(self.splits.current.as_deref()?)
    }

    fn parse_run_from_path(path: &Path) -> Option<(Run, bool)> {
        let file = fs::read(path).ok()?;
        let parsed_run = composite::parse(&file, Some(path)).ok()?;
        Some((parsed_run.run, parsed_run.kind == TimerKind::LiveSplit))
    }

    fn parse_layout(&mut self, timer: &Timer) -> Option<Layout> {
        if let Some(linked_layout) = timer.run().linked_layout() {
            match linked_layout {
                LinkedLayout::Default => {
                    self.general.can_save_layout = false;
                    self.general.layout = None;
                    self.save_config();
                    return None;
                }
                LinkedLayout::Path(path) => {
                    if let Ok((layout, can_save)) = Self::parse_layout_with_path(Path::new(path)) {
                        self.general.can_save_layout = can_save;
                        self.general.layout = Some(path.into());
                        self.save_config();
                        return Some(layout);
                    }
                }
            }
        }

        let (layout, can_save) =
            Self::parse_layout_with_path(self.general.layout.as_deref()?).ok()?;
        self.general.can_save_layout = can_save;
        Some(layout)
    }

    fn parse_layout_with_path(path: &Path) -> ConfigResult<(Layout, bool)> {
        let file = fs::read_to_string(path)?;
        if let Ok(settings) = LayoutSettings::from_json(Cursor::new(&file)) {
            return Ok((Layout::from_settings(settings), true));
        }
        layout::parser::parse(&file)
            .map(|layout| (layout, false))
            .map_err(Into::into)
    }
}

fn config_path() -> PathBuf {
    ProjectDirs::from("org", "LiveSplit", "LiveSplit One")
        .map(|dirs| dirs.data_local_dir().join("config.yml"))
        .unwrap_or_else(|| PathBuf::from("config.yml"))
}

pub fn default_run() -> Run {
    let mut run = Run::new();
    run.push_segment(Segment::new("Time"));
    run
}
