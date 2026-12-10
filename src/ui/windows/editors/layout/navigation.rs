//! Layout-editor destinations and their remapping across component edits.
//! The live core editor owns values and decides where structural edits land.
//! A bookmark names a row only in that editor's current flattened tree.

use crate::ui::{
    commands::LayoutEditorWindowCommand,
    settings_table::{SettingBinding, SettingControl, SettingTextChrome},
    windows::editors::{
        layout::{LayoutEditorWindow, SettingsTab, sync::current_settings_description},
        navigation::Direction,
    },
};
use livesplit_core::{layout::editor::State, settings::Value};
use livesplit_gui::widgets::Update;
use std::mem;

#[derive(Clone, Copy)]
pub struct Visit {
    tab: SettingsTab,
    row: usize,
    scroll: f32,
}

impl Visit {
    fn destination(self) -> (SettingsTab, usize) {
        (self.tab, self.row)
    }

    fn panel(self) -> Panel {
        match self.tab {
            SettingsTab::Layout => Panel::Layout,
            SettingsTab::Component => Panel::Component(self.row),
        }
    }
}

/// General settings share one draft even when a different row is selected.
#[derive(Clone, Copy, Hash, Eq, PartialEq)]
pub enum Panel {
    Layout,
    Component(usize),
}

/// Keep the spelling of unfinished numeric inputs and hidden optional
/// overrides. Parsed values already live in core. Never reapply these as an
/// edit just because the user returns to the view.
pub struct TextDraft {
    index: usize,
    text: String,
    enabled: Option<bool>,
}

impl TextDraft {
    fn capture(binding: &SettingBinding, value: &Value) -> Option<Self> {
        let (handle, enabled, expected) = match (&binding.control, value) {
            (SettingControl::Text { handle, .. }, Value::UInt(n)) => (handle, None, n.to_string()),
            (SettingControl::Text { handle, .. }, Value::Int(n)) => (handle, None, n.to_string()),
            (SettingControl::OptionalText { control }, Value::OptionalUInt(n)) => (
                &control.handle,
                Some(control.enabled.get()),
                n.map(|n| n.to_string()).unwrap_or_default(),
            ),
            (SettingControl::OptionalText { control }, Value::OptionalString(s)) => (
                &control.handle,
                Some(control.enabled.get()),
                s.clone().unwrap_or_default(),
            ),
            _ => return None,
        };
        let text = handle.text();
        let toggle_changed = match value {
            Value::OptionalUInt(n) => enabled != Some(n.is_some()),
            Value::OptionalString(s) => enabled != Some(s.is_some()),
            _ => false,
        };
        (toggle_changed || text != expected).then_some(Self {
            index: binding.index,
            text,
            enabled,
        })
    }

    fn restore(self, binding: &SettingBinding) {
        let handle = match (&binding.control, self.enabled) {
            (SettingControl::Text { handle, .. }, None) => handle,
            (SettingControl::OptionalText { control }, Some(enabled)) => {
                control.enabled.set(enabled);
                &control.handle
            }
            _ => return,
        };
        handle.with_field_mut(|field| field.input.set_text_and_reset_history(self.text));
        // Recompute the field's validation feedback for the restored spelling.
        SettingTextChrome::read_value(handle);
    }
}

#[derive(Clone, Copy)]
pub enum ComponentEdit {
    Insert,
    Remove,
    Move,
}

/// Produce the new flat index of each surviving old row. Core selects the
/// inserted/moved subtree, so only that contiguous block of real components
/// changes order. Empty-group placeholders come and go independently of the
/// block. Match them by their surviving parent, never by label or row number.
fn surviving_rows(before: &State, after: &State, edit: ComponentEdit) -> Vec<Option<usize>> {
    let source = before.selected_component as usize;
    let selected = after.selected_component as usize;
    let mut order: Vec<_> = (0..before.components.len())
        .filter(|&i| !before.is_placeholder[i])
        .map(Some)
        .collect();
    let real_before =
        |state: &State, row| state.is_placeholder[..row].iter().filter(|&&p| !p).count();
    let start = real_before(before, source);
    let destination = real_before(after, selected) - usize::from(after.is_placeholder[selected]);
    match edit {
        ComponentEdit::Insert => {
            let count = real_before(after, after.components.len()) - order.len();
            order.splice(destination..destination, std::iter::repeat_n(None, count));
        }
        ComponentEdit::Remove | ComponentEdit::Move if !before.is_placeholder[source] => {
            let end = (source + 1..before.components.len())
                .find(|&i| before.indent_levels[i] <= before.indent_levels[source])
                .unwrap_or(before.components.len());
            let block = order.drain(start..real_before(before, end));
            if matches!(edit, ComponentEdit::Move) {
                let subtree: Vec<_> = block.collect();
                order.splice(destination..destination, subtree);
            }
        }
        _ => {}
    }

    let mut successors = vec![None; before.components.len()];
    for (old, new) in order
        .into_iter()
        .zip((0..after.components.len()).filter(|&i| !after.is_placeholder[i]))
    {
        if let Some(old) = old {
            successors[old] = Some(new);
            if before.is_placeholder.get(old + 1) == Some(&true)
                && after.is_placeholder.get(new + 1) == Some(&true)
            {
                successors[old + 1] = Some(new + 1);
            }
        }
    }
    successors
}

impl LayoutEditorWindow {
    /// A file-open command can replace the preview while this window is open.
    /// Drop all row-bound state together before dispatching input from the old UI.
    pub fn document_replaced(&mut self) {
        self.history = Default::default();
        self.text_drafts.clear();
        self.active_settings_tab = SettingsTab::Layout;
        self.action_buttons.scroll.restore(0.0);
        self.rebuild_root();
    }

    fn visit(&self) -> Visit {
        Visit {
            tab: self.active_settings_tab,
            row: self.selected_component,
            scroll: self.action_buttons.scroll.offset(),
        }
    }

    /// Save visible controls against their old owner before `select` changes
    /// the meaning of every settings index. A schema-changing edit invalidates
    /// the remaining bindings and is already represented in core.
    pub fn save_panel(&mut self) {
        let state = self.editor_state();
        let fields = current_settings_description(&state, self.active_settings_tab);
        let drafts: Vec<_> = self
            .setting_bindings
            .iter()
            .filter_map(|binding| {
                TextDraft::capture(binding, &fields.fields.get(binding.index)?.value)
            })
            .collect();
        // An input event ordinarily changes one control. Flush all changed
        // controls here, from one snapshot, because an accessibility action
        // need not blur the previously edited field.
        let panel = self.visit().panel();
        if self.flush_settings(fields) && !drafts.is_empty() {
            self.text_drafts.insert(panel, drafts);
        } else {
            self.text_drafts.remove(&panel);
        }
    }

    pub fn restore_text_drafts(&mut self) {
        if let Some(drafts) = self.text_drafts.remove(&self.visit().panel()) {
            for draft in drafts {
                if let Some(binding) = self
                    .setting_bindings
                    .iter()
                    .find(|b| b.index == draft.index)
                {
                    draft.restore(binding);
                }
            }
        }
    }

    pub fn choose_settings(&mut self) -> bool {
        let Some(row) = self.component_list.selected() else {
            return self
                .component_list
                .set_selected(Some(self.selected_component));
        };
        let next_tab = if row != self.selected_component {
            SettingsTab::Component
        } else {
            SettingsTab::from_index(self.settings_tab.selected())
        };
        if (next_tab, row) == self.visit().destination() {
            return false;
        }
        let previous = self.visit();
        self.save_panel();
        self.history.visit(previous);
        self.show_settings(next_tab, row);
        true
    }

    fn show_settings(&mut self, tab: SettingsTab, row: usize) {
        if row != self.selected_component {
            self.with_open_editor(|editor| editor.select(row));
            self.shared_layout.mark_editor_selection_changed();
        }
        self.active_settings_tab = tab;
        self.rebuild_root();
    }

    pub fn navigate(&mut self, direction: Direction) -> Update<LayoutEditorWindowCommand> {
        let Some(next) = self.history.step(direction, self.visit()) else {
            return Update::none();
        };
        self.save_panel();
        // Restoring a selection does not request keyboard focus. Retained
        // controls keep their focus and its existing keyboard or pointer styling.
        self.show_settings(next.tab, next.row);
        self.action_buttons.scroll.restore(next.scroll);
        Update::redraw()
    }

    /// Capture before the mutation; core's new selection is authoritative
    /// even when the removed item was the last child of a nested group.
    pub fn finish_component_edit(&mut self, before: &State, edit: ComponentEdit, tab: SettingsTab) {
        let after = self.editor_state();
        let rows = surviving_rows(before, &after, edit);
        let previous = self.visit();
        let current = (tab, after.selected_component as usize);
        self.history.reconcile(current, |visit| {
            visit.row = rows[visit.row]?;
            Some(visit.destination())
        });
        if let Some(row) = rows[previous.row]
            && (previous.tab, row) != current
        {
            self.history.visit(Visit { row, ..previous });
        }
        self.text_drafts = mem::take(&mut self.text_drafts)
            .into_iter()
            .filter_map(|(panel, drafts)| {
                let key = match panel {
                    Panel::Component(row) => Panel::Component(rows[row]?),
                    Panel::Layout => Panel::Layout,
                };
                Some((key, drafts))
            })
            .collect();

        self.shared_layout.mark_editor_modified();
        self.active_settings_tab = tab;
        self.rebuild_from_state(&after);
    }
}

#[cfg(test)]
mod tests {
    use crate::ui::windows::editors::layout::navigation::{ComponentEdit, surviving_rows};
    use livesplit_core::{
        Lang, Layout, LayoutEditor, component, layout::editor::State, settings::ImageCache,
    };

    fn snapshot(editor: &LayoutEditor) -> State {
        editor.state(&mut ImageCache::new(), Lang::English)
    }

    #[test]
    fn placeholders_follow_their_parent_and_duplicated_subtrees_have_new_identities() {
        let mut layout = Layout::new();
        layout.push(component::BlankSpace::new());
        let mut editor = LayoutEditor::new(layout).unwrap();
        let before = snapshot(&editor);
        editor.add_component(component::Group::new());
        let group = snapshot(&editor);
        assert!(group.is_placeholder[2]);
        assert_eq!(
            surviving_rows(&before, &group, ComponentEdit::Insert),
            [Some(0)]
        );

        editor.add_component(component::BlankSpace::new());
        let filled = snapshot(&editor);
        assert_eq!(
            surviving_rows(&group, &filled, ComponentEdit::Insert),
            [Some(0), Some(1), None]
        );

        editor.select(1);
        let source = snapshot(&editor);
        editor.duplicate_component();
        let duplicate = snapshot(&editor);
        assert_eq!(
            surviving_rows(&source, &duplicate, ComponentEdit::Insert),
            [Some(0), Some(1), Some(2)]
        );
        editor.move_component_up();
        let moved = snapshot(&editor);
        assert_eq!(
            surviving_rows(&duplicate, &moved, ComponentEdit::Move),
            [Some(0), Some(3), Some(4), Some(1), Some(2)]
        );

        editor.remove_component();
        let removed = snapshot(&editor);
        assert_eq!(
            surviving_rows(&moved, &removed, ComponentEdit::Remove),
            [Some(0), None, None, Some(1), Some(2)]
        );
    }
}
