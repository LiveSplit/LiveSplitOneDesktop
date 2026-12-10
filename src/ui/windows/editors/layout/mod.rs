//! Owns the layout editor's state, construction and private action/tab contracts.
//! Synchronization, controller dispatch, menu construction and widget presentation
//! live in child modules; SharedLayout owns preview/commit/discard storage. Callers
//! supply live language, keep handles on the UI thread and retain the shared timer
//! used for comparison/custom-variable options while the layout editor is open.
//! Shell controls and settings rows use the same appearance reader. Preference
//! changes refresh both, while ordinary settings edits retain the shell.

use crate::{
    layout::shared::SharedLayout,
    localization::{Label, LanguageHandle, resolve},
    ui::{
        editor_controls::EditorControls,
        settings_table::{ImageSelectButtonHandle, SettingBinding},
        windows::editors::navigation::History,
    },
};
use livesplit_core::{
    SharedTimer, layout::editor::State as LayoutEditorState, settings::ImageCache,
};
use livesplit_gui::{
    FontContext, PopupSourceId,
    theme::AppearanceHandle,
    widgets::{
        ButtonData, ButtonEnabledHandle, Column, PopupMenuActionMap, PopupMenuEntry,
        PopupMenuHandle, ScrollPosition, SegmentedControlHandle, SelectableListHandle,
        SelectableListItem, SlotHandle, Table,
    },
};
use std::{collections::HashMap, path::PathBuf};
use view::layout_editor_root;

mod controller;
mod menu;
mod navigation;
mod sync;
mod view;
mod window;

#[cfg(test)]
mod history_tests;
#[cfg(test)]
mod tests;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SettingsSyncResult {
    Unchanged,
    ChangedNoRebuild,
    ChangedNeedsRebuild,
}

impl SettingsSyncResult {
    const fn changed(self) -> bool {
        !matches!(self, Self::Unchanged)
    }

    const fn needs_rebuild(self) -> bool {
        matches!(self, Self::ChangedNeedsRebuild)
    }
}

pub struct LayoutEditorWindow {
    controls: EditorControls,
    root: Column<LayoutEditorAction>,
    shared_layout: SharedLayout,
    timer: SharedTimer,
    image_cache: ImageCache,
    action_buttons: ActionRailHandles,
    component_list: SelectableListHandle,
    add_component_menu: PopupMenuHandle,
    add_component_actions: PopupMenuActionMap<menu::AddComponentMenuAction>,
    add_component_menu_source: PopupSourceId,
    add_component_custom_variables: Vec<String>,
    settings_tab: SegmentedControlHandle,
    settings_panel: SlotHandle<LayoutEditorAction>,
    active_settings_tab: SettingsTab,
    // These are view bookmarks. The actual component settings belong to
    // the single live core draft for this window's entire lifetime.
    history: History<navigation::Visit>,
    text_drafts: HashMap<navigation::Panel, Vec<navigation::TextDraft>>,
    selected_component: usize,
    setting_bindings: Vec<SettingBinding>,
    // Construction precedes the first paint. Retaining the supplied font context
    // lets font settings use the runtime's families during that initial rebuild.
    fonts: Option<FontContext>,
    language: LanguageHandle,
    // Row reconstruction must keep the originating appearance owner. The reader
    // has no callbacks/native resources, so its drop position does not matter.
    appearance: AppearanceHandle,
}

#[derive(Clone)]
struct ActionRailHandles {
    // The controller fills this model before input is dispatched. Passing the
    // same identity to the action control keeps opening and result routing tied
    // to this editor without a window-level activation handoff.
    add_menu: PopupMenuHandle,
    add_source: PopupSourceId,
    scroll: ScrollPosition,
    remove: ButtonEnabledHandle,
    duplicate: ButtonEnabledHandle,
    move_up: ButtonEnabledHandle,
    move_down: ButtonEnabledHandle,
}

impl ActionRailHandles {
    fn new() -> Self {
        Self {
            add_menu: PopupMenuHandle::new(Vec::<PopupMenuEntry>::new()),
            add_source: PopupSourceId::new(),
            scroll: ScrollPosition::default(),
            remove: ButtonEnabledHandle::new(false),
            duplicate: ButtonEnabledHandle::new(false),
            move_up: ButtonEnabledHandle::new(false),
            move_down: ButtonEnabledHandle::new(false),
        }
    }
}

impl LayoutEditorWindow {
    /// Open with live language/appearance and runtime fonts, or
    /// retain configured families before font initialization. Keep it on the UI thread.
    pub fn new(
        shared_layout: SharedLayout,
        timer: SharedTimer,
        fonts: Option<FontContext>,
        language: LanguageHandle,
        appearance: AppearanceHandle,
        controls: &EditorControls,
    ) -> Self {
        shared_layout.open_editor();
        let action_buttons = ActionRailHandles::new();
        let component_list = SelectableListHandle::new(Vec::<SelectableListItem>::new(), None);
        let add_component_menu = action_buttons.add_menu.clone();
        let add_component_menu_source = action_buttons.add_source.clone();

        let settings_tab = SegmentedControlHandle::new(
            [
                resolve(Label::Layout, language.get()),
                resolve(Label::Component, language.get()),
            ],
            0,
        );

        // Root assembly needs a slot before rebuild_root populates it. Capture
        // the same owner for its empty border without changing editor open order.
        let settings_panel = SlotHandle::new(Table::with_style(appearance.get().table_style()));

        let root = layout_editor_root(
            action_buttons.clone(),
            component_list.clone(),
            settings_tab.clone(),
            settings_panel.clone(),
            language.clone(),
            appearance.clone(),
            &controls.popups,
        );

        let mut window = Self {
            controls: controls.clone(),
            root,
            shared_layout,
            // Comparison-backed component settings depend on the run that the
            // main timer is currently using. Holding the shared timer here lets
            // the reusable settings table ask for the current comparison list
            // whenever the editor rebuilds, instead of freezing a stale
            // snapshot at window-open time.
            timer,
            image_cache: ImageCache::new(),
            action_buttons,
            component_list,
            add_component_menu,
            add_component_actions: PopupMenuActionMap::new(),
            add_component_menu_source,
            add_component_custom_variables: Vec::new(),
            settings_tab,
            settings_panel,
            active_settings_tab: SettingsTab::Layout,
            history: History::default(),
            text_drafts: HashMap::new(),
            selected_component: 0,
            setting_bindings: Vec::new(),
            fonts,
            language,
            appearance,
        };

        window.rebuild_root();
        window
    }

    fn current_comparisons(&self) -> Vec<String> {
        self.timer
            .read()
            .expect("timer lock should not be poisoned")
            .run()
            .comparisons()
            .map(str::to_owned)
            .collect()
    }

    fn current_custom_variables(&self) -> Vec<String> {
        self.timer
            .read()
            .expect("timer lock should not be poisoned")
            .run()
            .metadata()
            .custom_variables()
            .map(|(name, _)| name.to_owned())
            .collect()
    }

    fn editor_state(&mut self) -> LayoutEditorState {
        let shared_layout = self.shared_layout.clone();
        let lang = self.language.get();
        let image_cache = &mut self.image_cache;
        shared_layout
            .try_with_editor_mut(|editor| editor.state(image_cache, lang))
            .expect("layout editor window should only exist while the editor is open")
    }

    fn with_open_editor<R>(&self, f: impl FnOnce(&mut livesplit_core::LayoutEditor) -> R) -> R {
        self.shared_layout
            .try_with_editor_mut(f)
            .expect("layout editor window should only exist while the editor is open")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsTab {
    Layout,
    Component,
}

impl SettingsTab {
    const fn index(self) -> usize {
        match self {
            Self::Layout => 0,
            Self::Component => 1,
        }
    }

    const fn from_index(index: usize) -> Self {
        match index {
            0 => Self::Layout,
            _ => Self::Component,
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
enum LayoutEditorCommand {
    ChooseImage(ImageSelectButtonHandle, Option<PathBuf>),
    OpenAddComponentMenu,
    MoveComponentTo(usize),
    RemoveComponent,
    DuplicateComponent,
    MoveComponentUp,
    MoveComponentDown,
    ApplySettingsControls,
    ConfirmClose,
    CancelClose,
}

// Widget data keeps the command independent of localization while retaining a
// live label for the shell, which outlives individual settings-panel rebuilds.
#[derive(Clone)]
pub struct LayoutEditorAction {
    command: LayoutEditorCommand,
    language: LanguageHandle,
}

impl LayoutEditorAction {
    fn new(command: LayoutEditorCommand, language: LanguageHandle) -> Self {
        Self { command, language }
    }
}

impl ButtonData for LayoutEditorAction {
    fn label(&self) -> &str {
        let label = match self.command {
            LayoutEditorCommand::ChooseImage(..) => Label::ChooseImage,
            LayoutEditorCommand::OpenAddComponentMenu => Label::AddComponent,
            LayoutEditorCommand::MoveComponentTo(_) => Label::MoveComponent,
            LayoutEditorCommand::RemoveComponent => Label::RemoveComponent,
            LayoutEditorCommand::DuplicateComponent => Label::DuplicateComponent,
            LayoutEditorCommand::MoveComponentUp => Label::MoveComponentUp,
            LayoutEditorCommand::MoveComponentDown => Label::MoveComponentDown,
            LayoutEditorCommand::ApplySettingsControls => Label::ApplySettingsControls,
            LayoutEditorCommand::ConfirmClose => Label::Ok,
            LayoutEditorCommand::CancelClose => Label::Cancel,
        };

        resolve(label, self.language.get())
    }
}
