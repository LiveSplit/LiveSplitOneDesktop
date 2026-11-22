//! Owns the Add Component menu's typed actions, entries, component creation and popup.
//! Widget layout and ordinary editor actions stay elsewhere. Callers build entries
//! with their typed action map on the UI thread; custom-variable indices refer to
//! the names captured for that menu. Input delivery applies additions before paint.

use crate::{
    localization::{Label, resolve},
    ui::windows::layout_editor_window::{LayoutEditorWindow, SettingsTab},
};
use livesplit_core::{Lang, component, layout::LayoutDirection};
use livesplit_gui::{
    PopupValue,
    widgets::{PopupMenuActionMap, PopupMenuEntry},
};

// Logical pixels: retain the menu's existing width for localized component names.
pub const ADD_COMPONENT_MENU_WIDTH: f64 = 244.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddComponentMenuAction {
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

pub fn build_add_component_menu_entries(
    layout_direction: LayoutDirection,
    custom_variables: &[String],
    lang: Lang,
) -> (
    Vec<PopupMenuEntry>,
    PopupMenuActionMap<AddComponentMenuAction>,
) {
    use AddComponentMenuAction as Action;

    let mut actions = PopupMenuActionMap::new();
    let mut section = |label, components: &[(Action, Label, Label)]| {
        PopupMenuEntry::submenu(
            resolve(label, lang),
            components.iter().map(|&(action, label, description)| {
                PopupMenuEntry::action(actions.insert(action), resolve(label, lang))
                    .with_tooltip(resolve(description, lang))
            }),
        )
    };

    let (group_label, group_description) = match layout_direction {
        LayoutDirection::Vertical => (Label::Row, Label::RowDescription),
        LayoutDirection::Horizontal => (Label::Column, Label::ColumnDescription),
    };

    // Keep the two alternative clocks with the pieces of a basic timer layout.
    // Graph plots the split deltas, so it belongs next to the numeric Delta.
    let mut entries = vec![
        section(
            Label::MainComponents,
            &[
                (
                    Action::Title,
                    Label::Title,
                    Label::ComponentTitleDescription,
                ),
                (
                    Action::Splits,
                    Label::Splits,
                    Label::ComponentSplitsDescription,
                ),
                (
                    Action::Timer,
                    Label::Timer,
                    Label::ComponentTimerDescription,
                ),
                (
                    Action::DetailedTimer,
                    Label::DetailedTimer,
                    Label::ComponentDetailedTimerDescription,
                ),
            ],
        ),
        section(
            Label::PaceAndComparisons,
            &[
                (
                    Action::CurrentComparison,
                    Label::CurrentComparison,
                    Label::ComponentCurrentComparisonDescription,
                ),
                (
                    Action::CurrentPace,
                    Label::CurrentPace,
                    Label::ComponentCurrentPaceDescription,
                ),
                (
                    Action::Delta,
                    Label::Delta,
                    Label::ComponentDeltaDescription,
                ),
                (
                    Action::Graph,
                    Label::Graph,
                    Label::ComponentGraphDescription,
                ),
                (
                    Action::PbChance,
                    Label::PbChance,
                    Label::ComponentPbChanceDescription,
                ),
            ],
        ),
        section(
            Label::SegmentsAndStatistics,
            &[
                (
                    Action::SegmentTime,
                    Label::SegmentTime,
                    Label::ComponentSegmentTimeDescription,
                ),
                (
                    Action::PreviousSegment,
                    Label::PreviousSegment,
                    Label::ComponentPreviousSegmentDescription,
                ),
                (
                    Action::PossibleTimeSave,
                    Label::PossibleTimeSave,
                    Label::ComponentPossibleTimeSaveDescription,
                ),
                (
                    Action::SumOfBest,
                    Label::SumOfBest,
                    Label::ComponentSumOfBestDescription,
                ),
                (
                    Action::TotalPlaytime,
                    Label::TotalPlaytime,
                    Label::ComponentTotalPlaytimeDescription,
                ),
            ],
        ),
        section(
            Label::TextAndLayout,
            &[
                (Action::Text, Label::Text, Label::ComponentTextDescription),
                (
                    Action::BlankSpace,
                    Label::BlankSpace,
                    Label::ComponentBlankSpaceDescription,
                ),
                (Action::Group, group_label, group_description),
                (
                    Action::Carousel,
                    Label::Carousel,
                    Label::ComponentCarouselDescription,
                ),
                (
                    Action::Separator,
                    Label::Separator,
                    Label::ComponentSeparatorDescription,
                ),
            ],
        ),
    ];

    if !custom_variables.is_empty() {
        entries.push(PopupMenuEntry::submenu(
            resolve(Label::Variables, lang),
            custom_variables.iter().enumerate().map(|(index, name)| {
                PopupMenuEntry::action(actions.insert(Action::CustomVariable(index)), name)
                    .with_tooltip(
                        resolve(Label::ComponentVariableDescription, lang).replace("{name}", name),
                    )
            }),
        ));
    }

    (entries, actions)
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
        // The root rebuild below already invalidates the selected tab.
        let _ = self
            .settings_tab
            .set_selected(SettingsTab::Component.index());
        self.rebuild_root();
    }

    pub fn apply_popup_result(&mut self, result: &livesplit_gui::PopupResult) -> bool {
        let Some(PopupValue::Menu(id)) = result.for_source(&self.add_component_menu_source) else {
            return false;
        };

        let Some(action) = self.add_component_actions.get(id).copied() else {
            return false;
        };

        self.apply_add_component_action(action);
        true
    }
}

#[cfg(test)]
mod tests {
    //! Pure menu labels/IDs and CPU component creation; no native popup effects.
    //! Custom names remain caller content and map to their captured menu positions.

    use crate::{
        localization::{LiveLanguage, SUPPORTED_LANGUAGES},
        ui::windows::{
            WindowWidget,
            layout_editor_window::{menu::*, tests},
        },
    };

    use livesplit_core::layout::ComponentSettings;
    use livesplit_gui::{FontContext, PopupResult, PopupValue, graphics::text::FontMgr};

    #[track_caller]
    fn section_items(entry: &PopupMenuEntry, section: Label, lang: Lang) -> &[PopupMenuEntry] {
        let PopupMenuEntry::Submenu { label, entries, .. } = entry else {
            panic!("expected a component submenu")
        };
        assert_eq!(label, resolve(section, lang));
        entries
    }

    #[track_caller]
    fn action_item(entry: &PopupMenuEntry) -> (usize, &str) {
        let PopupMenuEntry::Action { id, label, .. } = entry else {
            panic!("expected a selectable component")
        };
        (*id, label)
    }

    #[test]
    fn menu_groups_components_by_purpose_in_both_layout_directions() {
        use AddComponentMenuAction as Action;

        let names = ["fixture.{name}.β".to_owned(), "fixture.中".to_owned()];
        for &lang in SUPPORTED_LANGUAGES {
            for (direction, group_label, group_help) in [
                (LayoutDirection::Vertical, Label::Row, Label::RowDescription),
                (
                    LayoutDirection::Horizontal,
                    Label::Column,
                    Label::ColumnDescription,
                ),
            ] {
                for variables in [&names[..], &[]] {
                    let (entries, actions) =
                        build_add_component_menu_entries(direction, variables, lang);
                    let variable_actions = [Action::CustomVariable(0), Action::CustomVariable(1)];
                    let expected: &[(Label, &[Action])] = &[
                        (
                            Label::MainComponents,
                            &[
                                Action::Title,
                                Action::Splits,
                                Action::Timer,
                                Action::DetailedTimer,
                            ],
                        ),
                        (
                            Label::PaceAndComparisons,
                            &[
                                Action::CurrentComparison,
                                Action::CurrentPace,
                                Action::Delta,
                                Action::Graph,
                                Action::PbChance,
                            ],
                        ),
                        (
                            Label::SegmentsAndStatistics,
                            &[
                                Action::SegmentTime,
                                Action::PreviousSegment,
                                Action::PossibleTimeSave,
                                Action::SumOfBest,
                                Action::TotalPlaytime,
                            ],
                        ),
                        (
                            Label::TextAndLayout,
                            &[
                                Action::Text,
                                Action::BlankSpace,
                                Action::Group,
                                Action::Carousel,
                                Action::Separator,
                            ],
                        ),
                        (Label::Variables, &variable_actions[..variables.len()]),
                    ];
                    let mut sections = entries.iter();
                    for &(category, members) in expected {
                        if members.is_empty() {
                            continue;
                        }

                        let items = section_items(
                            sections.next().expect("the category exists"),
                            category,
                            lang,
                        );
                        assert_eq!(items.len(), members.len());

                        for (item, expected_action) in items.iter().zip(members) {
                            let (id, label) = action_item(item);
                            assert_eq!(actions.get(id), Some(expected_action));
                            let help = item
                                .tooltip()
                                .expect("every component explains what it adds");
                            assert_ne!(help, label);
                            match expected_action {
                                Action::Graph => assert_eq!(
                                    help,
                                    resolve(Label::ComponentGraphDescription, lang)
                                ),
                                Action::Group => {
                                    assert_eq!(label, resolve(group_label, lang));
                                    assert_eq!(help, resolve(group_help, lang));
                                }
                                Action::CustomVariable(index) => {
                                    assert_eq!(label, variables[*index]);
                                    assert!(help.contains(label));
                                    assert_eq!(
                                        help,
                                        resolve(Label::ComponentVariableDescription, lang)
                                            .replace("{name}", label)
                                    );
                                }
                                _ => {}
                            }
                        }
                    }
                    assert!(sections.next().is_none());
                }
            }
        }
    }

    #[test]
    fn selecting_splits_adds_the_localized_component_and_opens_its_settings() {
        let fonts = FontContext::new(FontMgr::new());
        for &lang in SUPPORTED_LANGUAGES {
            let language = LiveLanguage::new(lang);
            let mut editor = tests::window(&language, &fonts);
            let before = editor.editor_state();
            let entries = editor.add_component_menu.entries();
            let main_components = section_items(&entries[0], Label::MainComponents, lang);
            let (id, _) = main_components
                .iter()
                .map(action_item)
                .find(|(_, label)| *label == resolve(Label::Splits, lang))
                .expect("the main components include the localized Splits component");
            let result = PopupResult::new(
                editor.add_component_menu_source.clone(),
                PopupValue::Menu(id),
            );

            assert!(WindowWidget::popup_result(&mut editor, &result).needs_redraw);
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
            let Some(ComponentSettings::Splits(actual_settings)) =
                settings.components.get(actual.selected_component as usize)
            else {
                panic!("the menu selects the inserted splits component")
            };

            assert_eq!(
                serde_json::to_string(actual_settings).expect("component settings serialize"),
                serde_json::to_string(expected).expect("component settings serialize"),
            );
        }
    }
}
