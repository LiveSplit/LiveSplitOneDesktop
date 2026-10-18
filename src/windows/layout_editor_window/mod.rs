//! Owns the layout editor's state, construction and private action/tab contracts.
//! Synchronization, controller dispatch, menu construction and widget presentation
//! live in child modules; SharedLayout owns preview/commit/discard storage. Callers
//! keep the window and handles on the UI thread and retain the shared live timer
//! used for comparison/custom-variable options while the layout editor is open.

use livesplit_core::{
    Lang, SharedTimer, layout::editor::State as LayoutEditorState, settings::ImageCache,
};
use livesplit_gui::{
    FontContext, PopupSourceId,
    skia_safe::Point,
    widgets::{
        ButtonData, ButtonEnabledHandle, Column, PopupMenuEntry, PopupMenuHandle,
        SegmentedControlHandle, SelectableListHandle, SelectableListItem, Table, WidgetSlotHandle,
    },
};

use super::settings_table::SettingBinding;
use crate::{
    localization::{Label, current_or_auto_lang, resolve_current},
    shared_layout::SharedLayout,
};
use view::layout_editor_root;

mod controller;
mod menu;
mod sync;
mod view;
mod window;

#[derive(Clone, Copy, PartialEq, Eq)]
enum SettingsSyncResult {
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
    root: Column<LayoutEditorAction>,
    shared_layout: SharedLayout,
    timer: SharedTimer,
    image_cache: ImageCache,
    action_buttons: ActionRailHandles,
    component_list: SelectableListHandle,
    add_component_menu: PopupMenuHandle,
    add_component_menu_source: PopupSourceId,
    add_component_custom_variables: Vec<String>,
    settings_tab: SegmentedControlHandle,
    settings_panel: WidgetSlotHandle<LayoutEditorAction>,
    active_settings_tab: SettingsTab,
    setting_bindings: Vec<SettingBinding>,
    cursor_position: Option<Point>,
    // Construction precedes the first paint. Retaining the supplied font context
    // lets font settings use the runtime's families during that initial rebuild.
    fonts: Option<FontContext>,
}

#[derive(Clone)]
struct ActionRailHandles {
    remove: ButtonEnabledHandle,
    duplicate: ButtonEnabledHandle,
    move_up: ButtonEnabledHandle,
    move_down: ButtonEnabledHandle,
}

impl ActionRailHandles {
    fn new() -> Self {
        Self {
            remove: ButtonEnabledHandle::new(false),
            duplicate: ButtonEnabledHandle::new(false),
            move_up: ButtonEnabledHandle::new(false),
            move_down: ButtonEnabledHandle::new(false),
        }
    }
}

impl LayoutEditorWindow {
    /// Open an editor with its runtime's fonts, or retain only configured families
    /// when constructing content before font initialization. Keep it on the UI thread.
    pub fn new(
        shared_layout: SharedLayout,
        timer: SharedTimer,
        fonts: Option<FontContext>,
    ) -> Self {
        shared_layout.open_editor();
        let action_buttons = ActionRailHandles::new();
        let component_list = SelectableListHandle::new(Vec::<SelectableListItem>::new(), None);
        let add_component_menu = PopupMenuHandle::new(Vec::<PopupMenuEntry>::new());
        let settings_tab = SegmentedControlHandle::new(
            [
                resolve_current(Label::Layout),
                resolve_current(Label::Component),
            ],
            0,
        );
        let settings_panel = WidgetSlotHandle::new(Table::new());
        let root = layout_editor_root(
            action_buttons.clone(),
            component_list.clone(),
            settings_tab.clone(),
            settings_panel.clone(),
        );

        let mut window = Self {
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
            add_component_menu_source: PopupSourceId::new(),
            add_component_custom_variables: Vec::new(),
            settings_tab,
            settings_panel,
            active_settings_tab: SettingsTab::Layout,
            setting_bindings: Vec::new(),
            cursor_position: None,
            fonts,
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
        let image_cache = &mut self.image_cache;
        shared_layout
            .try_with_editor_mut(|editor| editor.state(image_cache, editor_language()))
            .expect("layout editor window should only exist while the editor is open")
    }

    fn with_open_editor<R>(&self, f: impl FnOnce(&mut livesplit_core::LayoutEditor) -> R) -> R {
        self.shared_layout
            .try_with_editor_mut(f)
            .expect("layout editor window should only exist while the editor is open")
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SettingsTab {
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

fn editor_language() -> Lang {
    current_or_auto_lang()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LayoutEditorAction {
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

impl ButtonData for LayoutEditorAction {
    fn label(&self) -> &str {
        match self {
            Self::OpenAddComponentMenu => resolve_current(Label::AddComponent),
            Self::MoveComponentTo(_) => resolve_current(Label::MoveComponent),
            Self::RemoveComponent => resolve_current(Label::RemoveComponent),
            Self::DuplicateComponent => resolve_current(Label::DuplicateComponent),
            Self::MoveComponentUp => resolve_current(Label::MoveComponentUp),
            Self::MoveComponentDown => resolve_current(Label::MoveComponentDown),
            Self::ApplySettingsControls => resolve_current(Label::ApplySettingsControls),
            Self::ConfirmClose => resolve_current(Label::Ok),
            Self::CancelClose => resolve_current(Label::Cancel),
        }
    }
}
