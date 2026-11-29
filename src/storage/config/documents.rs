//! Restore selected splits and layouts and record their history after successful opens or saves.
//!
//! The caller supplies the timer and resolved language. Configuration persistence owns
//! the on-disk format and write protection for sessions recovering from a failed load.

use crate::storage::{
    config::{Config, ConfigResult, FileStatus, SelectedFile},
    documents as document,
};
use livesplit_core::{Lang, Layout, Run, Timer, TimingMethod, run::LinkedLayout};
use livesplit_gui::{diagnostics, dpi::LogicalSize};
use std::path::{Path, PathBuf};

impl Config {
    /// Load the configured run, or create a default using the caller's language.
    pub fn parse_run_or_default(&mut self, lang: Lang) -> Run {
        let Some(selected) = &mut self.splits.current else {
            return document::default_run(lang);
        };
        match selected.restore(|path| document::read_run(path, lang)) {
            Ok(run) => {
                // The file's names may have changed in another application.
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

    /// New Splits has no source or direct-save destination. Previously opened
    /// documents keep their history entries and remembered timer preferences.
    pub fn clear_current_splits(&mut self) {
        self.splits.current = None;
    }

    /// An unavailable startup file still owns its selection. Only a new run
    /// without a source should suggest a name derived from the timer.
    pub fn splits_are_new(&self) -> bool {
        self.splits.current.is_none()
    }

    /// Select the default layout in memory. Its eventual window size belongs
    /// in the same preference write as the new selection.
    pub fn new_layout(&mut self, timer: Option<&mut Timer>, lang: Lang) -> Layout {
        self.layouts.clear_layout();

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

        self.layouts.set_layout(path, can_save);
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
        // Save As gives the destination its own record before we capture
        // its timer settings. The source keeps its own history and state.
        self.splits.file_current(source.run());
        self.splits.capture_current_state(source);
        self.save_config();
    }

    /// Return the native layout destination. Imported layouts and defaults
    /// need a chosen path before their settings can be written.
    pub fn direct_layout_save_path(&self) -> Option<PathBuf> {
        self.layouts.current.as_ref()?.direct_save_path()
    }

    /// File the layout only after its replacement succeeded. The saved size
    /// belongs to the same preferences snapshot as the destination.
    pub fn record_layout_save(&mut self, path: PathBuf, window_size: LogicalSize<f64>) {
        self.layouts.set_layout(path, true);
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
            document::Kind::Layout => self.layouts.current.as_ref(),
        }
    }

    /// The open splits file's path, borrowed for comparisons that must not
    /// allocate, such as the native menu's change checks.
    pub fn current_splits(&self) -> Option<&Path> {
        self.splits.current.as_ref()?.active_path()
    }

    /// Stable path order lets menu caches compare entries without allocating.
    /// The menu groups and sorts the visible game and category names itself.
    pub fn known_splits(&self) -> impl Iterator<Item = (&str, &str, &Path)> {
        self.splits
            .history
            .iter()
            .map(|(path, entry)| (entry.game.as_str(), entry.category.as_str(), path.as_path()))
    }

    pub fn current_layout_path(&self) -> Option<PathBuf> {
        self.current_layout().map(Path::to_owned)
    }

    /// The open layout file's path, borrowed for comparisons that must not
    /// allocate, such as the native menu's change checks.
    pub fn current_layout(&self) -> Option<&Path> {
        self.layouts.current.as_ref()?.active_path()
    }

    /// Every layout file opened or saved here, by path.
    pub fn known_layouts(&self) -> impl Iterator<Item = &Path> {
        self.layouts.history.iter().map(PathBuf::as_path)
    }

    /// Check a captured menu path against the current history. A splits file
    /// can move to another game or category after a save and still be known.
    pub fn knows_file(&self, kind: document::Kind, path: &Path) -> bool {
        match kind {
            document::Kind::Splits => self.splits.history.contains_key(path),
            document::Kind::Layout => self.layouts.history.contains(path),
        }
    }

    fn parse_layout(&mut self, timer: &Timer) -> Option<Layout> {
        if let Some(linked_layout) = timer.run().linked_layout() {
            match linked_layout {
                LinkedLayout::Default => {
                    if self.layouts.clear_layout() {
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
                        if self.layouts.set_layout(path.into(), can_save) {
                            self.save_config();
                        }
                        return Some(layout);
                    }
                }
            }
        }

        let selected = self.layouts.current.as_mut()?;
        let layout = selected
            .restore(document::read_layout)
            .inspect_err(|error| {
                diagnostics::report(format_args!(
                    "Cannot load configured layout {}: {error}; using the default layout",
                    selected.path.display()
                ));
            })
            .ok()?;
        // Only a successful open makes the selected path a known layout.
        if !self.layouts.history.contains(&selected.path) {
            self.layouts.history.insert(selected.path.clone());
        }
        Some(layout)
    }
}
