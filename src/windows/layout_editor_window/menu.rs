//! Owns the Add Component menu's existing IDs, entries, component creation and popup.
//! Widget layout and ordinary editor actions stay elsewhere. Callers publish/drain
//! menus on the UI thread; custom-variable IDs refer to the names captured when the
//! menu was rebuilt, and additions retain the existing dirty/selection/rebuild order.

use livesplit_core::{component, layout::LayoutDirection};
use livesplit_gui::{
    widgets::{PopupMenuEntry, open_popup_menu},
    winit::window::Window,
};

use super::{LayoutEditorWindow, SettingsTab, editor_language};
use crate::localization::{Label, resolve_current};

#[derive(Clone, Copy, PartialEq, Eq)]
enum AddComponentMenuAction {
    Title,
    Graph,
    Splits,
    DetailedTimer,
    Timer,
    CurrentComparison,
    CurrentPace,
    Delta,
    PbChance,
    PossibleTimeSave,
    PreviousSegment,
    SegmentTime,
    SumOfBest,
    Text,
    CustomVariable(usize),
    TotalPlaytime,
    BlankSpace,
    Group,
    Carousel,
    Separator,
}

impl AddComponentMenuAction {
    const CUSTOM_VARIABLE_BASE: usize = 1_000;

    const fn id(self) -> usize {
        match self {
            Self::Title => 0,
            Self::Graph => 1,
            Self::Splits => 2,
            Self::DetailedTimer => 3,
            Self::Timer => 4,
            Self::CurrentComparison => 5,
            Self::CurrentPace => 6,
            Self::Delta => 7,
            Self::PbChance => 8,
            Self::PossibleTimeSave => 9,
            Self::PreviousSegment => 10,
            Self::SegmentTime => 11,
            Self::SumOfBest => 12,
            Self::Text => 13,
            Self::CustomVariable(index) => Self::CUSTOM_VARIABLE_BASE + index,
            Self::TotalPlaytime => 14,
            Self::BlankSpace => 15,
            Self::Group => 16,
            Self::Carousel => 17,
            Self::Separator => 18,
        }
    }

    const fn from_id(id: usize) -> Option<Self> {
        if id >= Self::CUSTOM_VARIABLE_BASE {
            return Some(Self::CustomVariable(id - Self::CUSTOM_VARIABLE_BASE));
        }

        match id {
            0 => Some(Self::Title),
            1 => Some(Self::Graph),
            2 => Some(Self::Splits),
            3 => Some(Self::DetailedTimer),
            4 => Some(Self::Timer),
            5 => Some(Self::CurrentComparison),
            6 => Some(Self::CurrentPace),
            7 => Some(Self::Delta),
            8 => Some(Self::PbChance),
            9 => Some(Self::PossibleTimeSave),
            10 => Some(Self::PreviousSegment),
            11 => Some(Self::SegmentTime),
            12 => Some(Self::SumOfBest),
            13 => Some(Self::Text),
            14 => Some(Self::TotalPlaytime),
            15 => Some(Self::BlankSpace),
            16 => Some(Self::Group),
            17 => Some(Self::Carousel),
            18 => Some(Self::Separator),
            _ => None,
        }
    }
}

pub(super) fn build_add_component_menu_entries(
    layout_direction: LayoutDirection,
    custom_variables: &[String],
) -> Vec<PopupMenuEntry> {
    let mut entries = vec![PopupMenuEntry::submenu(
        resolve_current(Label::Primary),
        [
            PopupMenuEntry::action(
                AddComponentMenuAction::Title.id(),
                resolve_current(Label::Title),
            ),
            PopupMenuEntry::action(
                AddComponentMenuAction::Splits.id(),
                resolve_current(Label::Splits),
            ),
            PopupMenuEntry::action(
                AddComponentMenuAction::Graph.id(),
                resolve_current(Label::Graph),
            ),
            PopupMenuEntry::action(
                AddComponentMenuAction::CurrentComparison.id(),
                resolve_current(Label::CurrentComparison),
            ),
            PopupMenuEntry::action(
                AddComponentMenuAction::Text.id(),
                resolve_current(Label::Text),
            ),
        ],
    )];

    entries.extend([
        PopupMenuEntry::submenu(
            resolve_current(Label::Timers),
            [
                PopupMenuEntry::action(
                    AddComponentMenuAction::Timer.id(),
                    resolve_current(Label::Timer),
                ),
                PopupMenuEntry::action(
                    AddComponentMenuAction::DetailedTimer.id(),
                    resolve_current(Label::DetailedTimer),
                ),
                PopupMenuEntry::action(
                    AddComponentMenuAction::SegmentTime.id(),
                    resolve_current(Label::SegmentTime),
                ),
                PopupMenuEntry::action(
                    AddComponentMenuAction::TotalPlaytime.id(),
                    resolve_current(Label::TotalPlaytime),
                ),
            ],
        ),
        PopupMenuEntry::submenu(
            resolve_current(Label::TimeAnalysis),
            [
                PopupMenuEntry::action(
                    AddComponentMenuAction::CurrentPace.id(),
                    resolve_current(Label::CurrentPace),
                ),
                PopupMenuEntry::action(
                    AddComponentMenuAction::Delta.id(),
                    resolve_current(Label::Delta),
                ),
                PopupMenuEntry::action(
                    AddComponentMenuAction::PbChance.id(),
                    resolve_current(Label::PbChance),
                ),
                PopupMenuEntry::action(
                    AddComponentMenuAction::PossibleTimeSave.id(),
                    resolve_current(Label::PossibleTimeSave),
                ),
                PopupMenuEntry::action(
                    AddComponentMenuAction::PreviousSegment.id(),
                    resolve_current(Label::PreviousSegment),
                ),
                PopupMenuEntry::action(
                    AddComponentMenuAction::SumOfBest.id(),
                    resolve_current(Label::SumOfBest),
                ),
            ],
        ),
        PopupMenuEntry::submenu(
            resolve_current(Label::LayoutStructure),
            [
                PopupMenuEntry::action(
                    AddComponentMenuAction::Group.id(),
                    match layout_direction {
                        LayoutDirection::Vertical => resolve_current(Label::Row),
                        LayoutDirection::Horizontal => resolve_current(Label::Column),
                    },
                ),
                PopupMenuEntry::action(
                    AddComponentMenuAction::Carousel.id(),
                    resolve_current(Label::Carousel),
                ),
                PopupMenuEntry::action(
                    AddComponentMenuAction::BlankSpace.id(),
                    resolve_current(Label::BlankSpace),
                ),
                PopupMenuEntry::action(
                    AddComponentMenuAction::Separator.id(),
                    resolve_current(Label::Separator),
                ),
            ],
        ),
    ]);

    if !custom_variables.is_empty() {
        entries.push(PopupMenuEntry::submenu(
            resolve_current(Label::Variables),
            custom_variables.iter().enumerate().map(|(index, name)| {
                PopupMenuEntry::action(AddComponentMenuAction::CustomVariable(index).id(), name)
            }),
        ));
    }

    entries
}

impl LayoutEditorWindow {
    fn apply_add_component_action(&mut self, action: AddComponentMenuAction) {
        match action {
            AddComponentMenuAction::Title => {
                self.with_open_editor(|editor| editor.add_component(component::Title::default()))
            }
            AddComponentMenuAction::Graph => {
                self.with_open_editor(|editor| editor.add_component(component::Graph::default()))
            }
            AddComponentMenuAction::Splits => self.with_open_editor(|editor| {
                editor.add_component(component::Splits::new(editor_language()))
            }),
            AddComponentMenuAction::DetailedTimer => self.with_open_editor(|editor| {
                editor.add_component(Box::new(component::DetailedTimer::default()))
            }),
            AddComponentMenuAction::Timer => {
                self.with_open_editor(|editor| editor.add_component(component::Timer::default()))
            }
            AddComponentMenuAction::CurrentComparison => self.with_open_editor(|editor| {
                editor.add_component(component::CurrentComparison::default())
            }),
            AddComponentMenuAction::CurrentPace => self
                .with_open_editor(|editor| editor.add_component(component::CurrentPace::default())),
            AddComponentMenuAction::Delta => {
                self.with_open_editor(|editor| editor.add_component(component::Delta::default()))
            }
            AddComponentMenuAction::PbChance => {
                self.with_open_editor(|editor| editor.add_component(component::PbChance::default()))
            }
            AddComponentMenuAction::PossibleTimeSave => self.with_open_editor(|editor| {
                editor.add_component(component::PossibleTimeSave::default())
            }),
            AddComponentMenuAction::PreviousSegment => self.with_open_editor(|editor| {
                editor.add_component(component::PreviousSegment::default())
            }),
            AddComponentMenuAction::SegmentTime => self
                .with_open_editor(|editor| editor.add_component(component::SegmentTime::default())),
            AddComponentMenuAction::SumOfBest => self
                .with_open_editor(|editor| editor.add_component(component::SumOfBest::default())),
            AddComponentMenuAction::Text => {
                self.with_open_editor(|editor| editor.add_component(component::Text::default()))
            }
            AddComponentMenuAction::CustomVariable(index) => {
                let Some(name) = self.add_component_custom_variables.get(index).cloned() else {
                    return;
                };

                self.with_open_editor(|editor| {
                    let mut component = component::Text::new();
                    component.settings_mut().text = component::text::Text::Variable(name, true);
                    editor.add_component(component);
                })
            }
            AddComponentMenuAction::TotalPlaytime => self.with_open_editor(|editor| {
                editor.add_component(component::TotalPlaytime::default())
            }),
            AddComponentMenuAction::BlankSpace => {
                self.with_open_editor(|editor| editor.add_component(component::BlankSpace::new()))
            }
            AddComponentMenuAction::Group => {
                self.with_open_editor(|editor| editor.add_component(component::Group::new()))
            }
            AddComponentMenuAction::Carousel => {
                self.with_open_editor(|editor| editor.add_component(component::Carousel::new()))
            }
            AddComponentMenuAction::Separator => {
                self.with_open_editor(|editor| editor.add_component(component::Separator::new()))
            }
        }

        self.shared_layout.mark_editor_modified();
        self.active_settings_tab = SettingsTab::Component;
        let _ = self
            .settings_tab
            .set_selected(SettingsTab::Component.index());
        self.rebuild_root();
    }

    pub(super) fn apply_pending_popup_actions(&mut self) {
        while let Some(action_id) = self.add_component_menu.take_selected_action() {
            let Some(action) = AddComponentMenuAction::from_id(action_id) else {
                continue;
            };
            self.apply_add_component_action(action);
        }
    }

    pub(super) fn open_add_component_menu(&mut self, window: &dyn Window) -> bool {
        let Some(cursor_position) = self.cursor_position else {
            return false;
        };

        open_popup_menu(
            window,
            self.add_component_menu_source.clone(),
            self.add_component_menu.clone(),
            cursor_position,
            244.0,
        )
    }
}
