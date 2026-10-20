//! Owns the Add Component menu's existing IDs, entries, component creation and popup.
//! Widget layout and ordinary editor actions stay elsewhere. Callers publish/drain
//! menus on the UI thread; custom-variable IDs refer to the names captured when the
//! menu was rebuilt, and additions follow a fixed dirty/selection/rebuild order.

use livesplit_core::{Lang, component, layout::LayoutDirection};
use livesplit_gui::{
    widgets::{PopupMenuEntry, Widget, open_popup_menu},
    winit::window::Window,
};

use super::{LayoutEditorWindow, SettingsTab};
use crate::localization::{Label, resolve};

// Logical pixels: retain the menu's existing width for localized component names.
const ADD_COMPONENT_MENU_WIDTH: f64 = 244.0;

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
    lang: Lang,
) -> Vec<PopupMenuEntry> {
    let mut entries = vec![PopupMenuEntry::submenu(
        resolve(Label::Primary, lang),
        [
            PopupMenuEntry::action(
                AddComponentMenuAction::Title.id(),
                resolve(Label::Title, lang),
            ),
            PopupMenuEntry::action(
                AddComponentMenuAction::Splits.id(),
                resolve(Label::Splits, lang),
            ),
            PopupMenuEntry::action(
                AddComponentMenuAction::Graph.id(),
                resolve(Label::Graph, lang),
            ),
            PopupMenuEntry::action(
                AddComponentMenuAction::CurrentComparison.id(),
                resolve(Label::CurrentComparison, lang),
            ),
            PopupMenuEntry::action(
                AddComponentMenuAction::Text.id(),
                resolve(Label::Text, lang),
            ),
        ],
    )];

    entries.extend([
        PopupMenuEntry::submenu(
            resolve(Label::Timers, lang),
            [
                PopupMenuEntry::action(
                    AddComponentMenuAction::Timer.id(),
                    resolve(Label::Timer, lang),
                ),
                PopupMenuEntry::action(
                    AddComponentMenuAction::DetailedTimer.id(),
                    resolve(Label::DetailedTimer, lang),
                ),
                PopupMenuEntry::action(
                    AddComponentMenuAction::SegmentTime.id(),
                    resolve(Label::SegmentTime, lang),
                ),
                PopupMenuEntry::action(
                    AddComponentMenuAction::TotalPlaytime.id(),
                    resolve(Label::TotalPlaytime, lang),
                ),
            ],
        ),
        PopupMenuEntry::submenu(
            resolve(Label::TimeAnalysis, lang),
            [
                PopupMenuEntry::action(
                    AddComponentMenuAction::CurrentPace.id(),
                    resolve(Label::CurrentPace, lang),
                ),
                PopupMenuEntry::action(
                    AddComponentMenuAction::Delta.id(),
                    resolve(Label::Delta, lang),
                ),
                PopupMenuEntry::action(
                    AddComponentMenuAction::PbChance.id(),
                    resolve(Label::PbChance, lang),
                ),
                PopupMenuEntry::action(
                    AddComponentMenuAction::PossibleTimeSave.id(),
                    resolve(Label::PossibleTimeSave, lang),
                ),
                PopupMenuEntry::action(
                    AddComponentMenuAction::PreviousSegment.id(),
                    resolve(Label::PreviousSegment, lang),
                ),
                PopupMenuEntry::action(
                    AddComponentMenuAction::SumOfBest.id(),
                    resolve(Label::SumOfBest, lang),
                ),
            ],
        ),
        PopupMenuEntry::submenu(
            resolve(Label::LayoutStructure, lang),
            [
                PopupMenuEntry::action(
                    AddComponentMenuAction::Group.id(),
                    match layout_direction {
                        LayoutDirection::Vertical => resolve(Label::Row, lang),
                        LayoutDirection::Horizontal => resolve(Label::Column, lang),
                    },
                ),
                PopupMenuEntry::action(
                    AddComponentMenuAction::Carousel.id(),
                    resolve(Label::Carousel, lang),
                ),
                PopupMenuEntry::action(
                    AddComponentMenuAction::BlankSpace.id(),
                    resolve(Label::BlankSpace, lang),
                ),
                PopupMenuEntry::action(
                    AddComponentMenuAction::Separator.id(),
                    resolve(Label::Separator, lang),
                ),
            ],
        ),
    ]);

    if !custom_variables.is_empty() {
        entries.push(PopupMenuEntry::submenu(
            resolve(Label::Variables, lang),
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
                editor.add_component(component::Splits::new(self.language.get()))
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

    pub(super) fn apply_popup_result(&mut self, result: &livesplit_gui::PopupResult) -> bool {
        let Some(livesplit_gui::PopupValue::Menu(id)) =
            result.for_source(&self.add_component_menu_source)
        else {
            return false;
        };
        let Some(action) = AddComponentMenuAction::from_id(id) else {
            return false;
        };
        self.apply_add_component_action(action);
        true
    }

    pub(super) fn open_add_component_menu(&mut self, window: &dyn Window, keyboard: bool) -> bool {
        if keyboard {
            let Some(rect) = self.root.focused_rect() else {
                return false;
            };
            return self.add_component_menu.open_from_keyboard(
                window,
                self.add_component_menu_source.clone(),
                livesplit_gui::skia_safe::Point::new(rect.left, rect.bottom),
                ADD_COMPONENT_MENU_WIDTH,
                &self.popups,
            );
        }
        let Some(cursor_position) = self.cursor_position else {
            return false;
        };

        open_popup_menu(
            window,
            self.add_component_menu_source.clone(),
            self.add_component_menu.clone(),
            cursor_position,
            ADD_COMPONENT_MENU_WIDTH,
            &self.popups,
        )
    }
}

#[cfg(test)]
mod tests {
    //! Pure menu labels/IDs and CPU component creation; no native popup effects.
    //! Custom names remain caller content and map to their captured menu positions.

    use super::*;
    use crate::localization::{LiveLanguage, SUPPORTED_LANGUAGES};
    use livesplit_gui::{FontContext, skia_safe::FontMgr};

    #[test]
    fn menu_language_preserves_action_ids_custom_names_and_new_splits_defaults() {
        let fonts = FontContext::new(FontMgr::new());
        let names = ["fixture.β".to_owned(), "fixture.中".to_owned()];
        for &lang in SUPPORTED_LANGUAGES {
            for (direction, group_label) in [
                (LayoutDirection::Vertical, Label::Row),
                (LayoutDirection::Horizontal, Label::Column),
            ] {
                let entries = build_add_component_menu_entries(direction, &names, lang);
                let PopupMenuEntry::Submenu {
                    label,
                    entries: primary,
                    ..
                } = &entries[0]
                else {
                    panic!("the first section contains primary components")
                };
                assert_eq!(label, resolve(Label::Primary, lang));
                assert!(
                    matches!(&primary[1], PopupMenuEntry::Action {id, label, ..} if *id == AddComponentMenuAction::Splits.id() && label == resolve(Label::Splits, lang))
                );
                let structure = entries
                    .iter()
                    .find_map(|entry| match entry {
                        PopupMenuEntry::Submenu { label, entries, .. }
                            if label == resolve(Label::LayoutStructure, lang) =>
                        {
                            Some(entries)
                        }
                        _ => None,
                    })
                    .expect("the structure section exists");
                assert!(
                    matches!(&structure[0], PopupMenuEntry::Action {id, label, ..} if *id == AddComponentMenuAction::Group.id() && label == resolve(group_label, lang))
                );
                let PopupMenuEntry::Submenu {
                    label,
                    entries: variables,
                    ..
                } = entries.last().expect("custom names append a section")
                else {
                    panic!("custom variables form a submenu")
                };
                assert_eq!(label, resolve(Label::Variables, lang));
                for (index, name) in names.iter().enumerate() {
                    assert!(
                        matches!(&variables[index], PopupMenuEntry::Action {id, label, ..} if *id == AddComponentMenuAction::CustomVariable(index).id() && label == name)
                    );
                }
            }
            let language = LiveLanguage::new(lang);
            let mut editor = super::super::tests::window(&language, &fonts);
            let before = editor.editor_state();
            editor.apply_add_component_action(AddComponentMenuAction::Splits);
            let actual = editor.editor_state();
            assert_eq!(actual.components.len(), before.components.len() + 1);
            assert_eq!(actual.selected_component, before.selected_component + 1);
            assert_eq!(
                editor.active_settings_tab.index(),
                SettingsTab::Component.index()
            );
            let expected_component = component::Splits::new(lang);
            let expected = expected_component.settings();
            let settings = editor.shared_layout.settings();
            let Some(livesplit_core::layout::ComponentSettings::Splits(actual_settings)) =
                settings.components.get(actual.selected_component as usize)
            else {
                panic!("the menu selects the inserted splits component")
            };
            assert_eq!(
                serde_yaml::to_value(actual_settings).expect("component settings serialize"),
                serde_yaml::to_value(expected).expect("component settings serialize"),
            );
        }
    }
}
