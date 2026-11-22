//! Reversible site-field invalidation while game/category names are edited.
//!
//! Each editor owns these draft snapshots. Custom variables and run association
//! remain Core's responsibility; callers invoke transitions only while the site
//! integration is enabled and discard snapshots when that setting changes.

use crate::integrations::speedrun_com::{GameInfo, prepare_metadata_change};
use livesplit_core::{RunEditor, run::RunMetadata};
use std::collections::HashMap;

/// Site choices retained for exact game/category drafts in one open editor.
/// Dropping or clearing the cache never mutates the currently selected run.
#[derive(Default)]
pub struct Drafts {
    values: HashMap<(String, String), Fields>,
}

struct Fields {
    variables: Vec<(String, String)>,
    region: String,
    platform: String,
    emulator: bool,
}

impl Fields {
    fn capture(metadata: &RunMetadata) -> Self {
        Self {
            variables: metadata
                .speedrun_com_variables()
                .map(|(name, value)| (name.into(), value.into()))
                .collect(),
            region: metadata.region_name().into(),
            platform: metadata.platform_name().into(),
            emulator: metadata.uses_emulator(),
        }
    }

    fn is_empty(&self) -> bool {
        self.variables.is_empty()
            && self.region.is_empty()
            && self.platform.is_empty()
            && !self.emulator
    }

    fn restore(&self, editor: &mut RunEditor) {
        let names: Vec<_> = editor
            .run()
            .metadata()
            .speedrun_com_variables()
            .map(|(name, _)| name.to_owned())
            .collect();

        for name in names {
            editor.remove_speedrun_com_variable(&name);
        }

        for (name, value) in &self.variables {
            editor.set_speedrun_com_variable(name.as_str(), value.as_str());
        }

        editor.set_region_name(self.region.as_str());
        editor.set_platform_name(self.platform.as_str());
        editor.set_emulator_usage(self.emulator);
    }

    fn restore_category(&self, editor: &mut RunEditor, category: &str, info: &GameInfo) {
        let Some(category) = info.category(category) else {
            return;
        };

        // Region, platform and global variables are shared across categories.
        // Returning to an earlier category must restore only its scoped fields,
        // preserving global choices edited while another category was active.
        for variable in &info.game.variables.data {
            if variable.category.as_deref() != Some(&category.id)
                || !variable.applies_to(Some(category))
            {
                continue;
            }

            if let Some((_, value)) = self
                .variables
                .iter()
                .find(|(name, _)| name == &variable.name)
            {
                editor.set_speedrun_com_variable(variable.name.as_str(), value.as_str());
            } else {
                editor.remove_speedrun_com_variable(&variable.name);
            }
        }
    }
}

impl Drafts {
    /// Forget earlier name choices while preserving the current draft's fields.
    pub fn clear(&mut self) {
        self.values.clear();
    }

    /// Temporarily invalidate fields for the new name, restoring an earlier
    /// draft when typing or undo returns to that exact game/category pair.
    pub fn prepare(
        &mut self,
        editor: &mut RunEditor,
        game: &str,
        category: &str,
        info: Option<&GameInfo>,
    ) {
        let game_changed = editor.run().game_name() != game;

        let previous = (
            editor.run().game_name().to_owned(),
            editor.run().category_name().to_owned(),
        );

        let next = (game.to_owned(), category.to_owned());

        if previous == next {
            return;
        }

        // This work is proportional to the changed names and site fields, never
        // the segment list, and only runs on edits. Empty intermediate prefixes
        // need no snapshot. An existing empty draft must still replace its old
        // value, so deliberately cleared fields cannot reappear on a later undo.
        let fields = Fields::capture(editor.run().metadata());

        if !fields.is_empty() || self.values.contains_key(&previous) {
            self.values.insert(previous, fields);
        }

        prepare_metadata_change(editor, game, category, info);

        if let Some(fields) = self.values.get(&next) {
            if game_changed {
                fields.restore(editor);
            } else if let Some(info) = info {
                fields.restore_category(editor, category, info);
            }
        }

        // Do not restore run IDs: Core invalidates an association when names or
        // other run data change. Restoring one here could associate an edited
        // Personal Best with the wrong submitted run.
    }
}
