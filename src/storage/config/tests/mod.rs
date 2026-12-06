//! Language inputs and file recovery through instance-owned configurations.
//!
//! Fixtures use temporary files, never maintainer data or global language.
//! Rejected opens are checked before calling operations that could persist
//! accepted paths; regression failures must not write application preferences.

mod history;
mod language;
mod recovery;
mod storage;

use crate::storage::{config::*, documents::default_run};
use livesplit_core::{Layout, layout::LayoutSettings, run::saver::livesplit};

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
    ) -> Result<Option<Layout>, document::OpenError> {
        Ok(self.apply_splits_file(timer, document::RunFile::read(path)?, lang)?)
    }

    fn open_layout(
        &mut self,
        timer: Option<&mut Timer>,
        path: &Path,
    ) -> Result<Layout, document::OpenError> {
        Ok(self.apply_layout_file(timer, document::LayoutFile::read(path.into())?))
    }
}

#[track_caller]
fn layout_bytes(settings: &LayoutSettings) -> Vec<u8> {
    let mut bytes = Vec::new();
    settings.write_json(&mut bytes).unwrap();
    bytes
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
