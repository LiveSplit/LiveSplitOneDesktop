//! Windowless contracts for localized editor menus, prompt payloads and copy names.
//!
//! Tests supply every supported language directly and never publish preferences or
//! open dialogs. Numeric menu IDs intentionally capture the controller protocol;
//! caller-authored text and owned submit payloads must survive presentation intact.

use crate::{
    localization::{Label, SUPPORTED_LANGUAGES, resolve},
    ui::windows::{
        TextPromptSubmit,
        editors::splits::{
            auto_splitter::AutoSplitterCommand,
            comparisons::{
                ComparisonsCommand, build_cleaning_menu_entries,
                build_comparison_header_menu_entries, build_comparisons_menu_entries,
                comparison_name_prompt_config, goal_comparison_prompt_config,
                next_copy_comparison_name, rename_comparison_prompt_config,
            },
            metadata::build_game_icon_menu_entries,
            segments::{SegmentCommand, build_segment_icon_menu_entries},
            shell::action::SplitsEditorCommand,
            variables::{VariablesCommand, custom_variable_prompt_config},
        },
    },
};
use livesplit_core::{Lang, Run};
use livesplit_gui::widgets::{ButtonData, PopupMenuEntry};
use std::{mem, ptr, rc::Rc};

#[test]
fn live_button_data_keeps_command_identity_and_tracks_only_its_own_reader() {
    use crate::localization::LiveLanguage;
    let mut language = LiveLanguage::new(Lang::English);
    let independent = LiveLanguage::new(Lang::Japanese);
    let cases = [
        (
            SplitsEditorCommand::Segments(SegmentCommand::CreateGroup),
            Label::CreateGroup,
        ),
        (
            SplitsEditorCommand::Segments(SegmentCommand::RemoveGroup),
            Label::RemoveGroup,
        ),
        (
            SplitsEditorCommand::AutoSplitter(AutoSplitterCommand::ChooseAutoSplitter),
            Label::Open,
        ),
        (
            SplitsEditorCommand::AutoSplitter(AutoSplitterCommand::LoadAutoSplitterCatalog),
            Label::LoadAutoSplitterCatalog,
        ),
        (
            SplitsEditorCommand::AutoSplitter(AutoSplitterCommand::DownloadAutoSplitter),
            Label::ActivateAutoSplitter,
        ),
        (
            SplitsEditorCommand::AutoSplitter(AutoSplitterCommand::DeactivateAutoSplitter),
            Label::DeactivateAutoSplitter,
        ),
        (
            SplitsEditorCommand::AutoSplitter(AutoSplitterCommand::AutoSplitterWebsite(
                "https://example.org/".into(),
            )),
            Label::AutoSplitterWebsite,
        ),
        (
            SplitsEditorCommand::AutoSplitter(AutoSplitterCommand::CancelAutoSplitterDownload),
            Label::Cancel,
        ),
        (
            SplitsEditorCommand::AutoSplitter(AutoSplitterCommand::ChooseAutoSplitterSettingFile(
                "  module.key 設定  ".into(),
            )),
            Label::Open,
        ),
        (
            SplitsEditorCommand::AutoSplitter(AutoSplitterCommand::ResetAutoSplitterSettings),
            Label::ResetToDefaults,
        ),
        (
            SplitsEditorCommand::Comparisons(ComparisonsCommand::OpenComparisonsMenu),
            Label::ComparisonsMenu,
        ),
        (
            SplitsEditorCommand::Comparisons(ComparisonsCommand::OpenCleaningMenu),
            Label::CleaningMenu,
        ),
        (
            SplitsEditorCommand::Variables(VariablesCommand::OpenAddVariablePrompt),
            Label::AddVariable,
        ),
        (
            SplitsEditorCommand::Segments(SegmentCommand::InsertSegmentAbove),
            Label::InsertAbove,
        ),
        (
            SplitsEditorCommand::Segments(SegmentCommand::InsertSegmentBelow),
            Label::InsertBelow,
        ),
        (
            SplitsEditorCommand::Segments(SegmentCommand::RemoveSegments),
            Label::RemoveSegment,
        ),
        (
            SplitsEditorCommand::Segments(SegmentCommand::MoveSegmentsUp),
            Label::MoveUp,
        ),
        (
            SplitsEditorCommand::Segments(SegmentCommand::MoveSegmentsDown),
            Label::MoveDown,
        ),
        (
            SplitsEditorCommand::Variables(VariablesCommand::RemoveCustomVariable(
                "  authored.変数  ".into(),
            )),
            Label::Delete,
        ),
        (SplitsEditorCommand::ConfirmClose, Label::Ok),
        (SplitsEditorCommand::CancelClose, Label::Cancel),
    ];

    for (command, label) in cases {
        let data = command.clone().with_language(&language.reader());
        let other = command.clone().with_language(&independent.reader());

        for lang in SUPPORTED_LANGUAGES.iter().copied().chain([Lang::English]) {
            language.set(lang);
            assert_eq!(data.label(), resolve(label, lang));
            assert_eq!(other.label(), resolve(label, Lang::Japanese));
            assert!(data.command == command);
            assert!(data.command == other.command);
        }
    }
}

fn assert_actions(
    entries: Vec<PopupMenuEntry>,
    expected: &[(usize, Label, bool, Option<Label>)],
    lang: Lang,
) {
    assert_eq!(entries.len(), expected.len());

    for (entry, &(expected_id, expected_label, expected_enabled, expected_tooltip)) in
        entries.into_iter().zip(expected)
    {
        let PopupMenuEntry::Action {
            id,
            label,
            enabled,
            active,
            dirty,
            icon,
            tooltip,
        } = entry
        else {
            panic!("editor menus contain only actions");
        };

        assert_eq!(id, expected_id);
        assert_eq!(label, resolve(expected_label, lang));
        assert_eq!(enabled, expected_enabled);
        assert!(!active);
        assert!(!dirty);
        assert!(icon.is_none());
        assert_eq!(
            tooltip.as_deref(),
            expected_tooltip.map(|label| resolve(label, lang))
        );
    }
}

#[test]
fn menus_use_supplied_language_and_preserve_action_order_and_availability() {
    for &lang in SUPPORTED_LANGUAGES {
        assert_actions(
            build_comparison_header_menu_entries(lang),
            &[
                (0, Label::RenameComparison, true, None),
                (1, Label::CopyComparison, true, None),
                (2, Label::RemoveComparison, true, None),
            ],
            lang,
        );

        for has_icon in [false, true] {
            assert_actions(
                build_segment_icon_menu_entries(has_icon, lang),
                &[
                    (0, Label::SetSegmentIcon, true, None),
                    (1, Label::RemoveSegmentIcon, has_icon, None),
                ],
                lang,
            );

            // An inherited segment icon retains its disabled removal action;
            // an absent game icon instead omits that action entirely.
            let game_actions = [
                (0, Label::SetIcon, true, None),
                (1, Label::RemoveIcon, true, None),
            ];

            assert_actions(
                build_game_icon_menu_entries(has_icon, lang),
                &game_actions[..if has_icon { 2 } else { 1 }],
                lang,
            );
        }

        assert_actions(
            build_comparisons_menu_entries(lang),
            &[
                (
                    0,
                    Label::AddComparison,
                    true,
                    Some(Label::AddComparisonDescription),
                ),
                (
                    1,
                    Label::ImportComparison,
                    true,
                    Some(Label::ImportComparisonDescription),
                ),
                (
                    2,
                    Label::GenerateGoalComparison,
                    true,
                    Some(Label::GenerateGoalComparisonDescription),
                ),
                (
                    3,
                    Label::CopyComparison,
                    true,
                    Some(Label::CopyComparisonDescription),
                ),
            ],
            lang,
        );

        assert_actions(
            build_cleaning_menu_entries(lang),
            &[
                (
                    0,
                    Label::ClearOnlyHistory,
                    true,
                    Some(Label::ClearOnlyHistoryDescription),
                ),
                (
                    1,
                    Label::ClearAllTimes,
                    true,
                    Some(Label::ClearAllTimesDescription),
                ),
                (
                    2,
                    Label::CleanSumOfBest,
                    true,
                    Some(Label::CleanSumOfBestDescription),
                ),
            ],
            lang,
        );
    }
}

#[test]
fn prompts_use_supplied_language_and_preserve_defaults_and_owned_submissions() {
    const DEFAULT_NAME: &str = "  user: 比較 <tag>\r\n";

    for &lang in SUPPORTED_LANGUAGES {
        for (title, description, confirm, submit) in [
            (
                Label::AddComparison,
                Label::AddComparisonPrompt,
                Label::Add,
                TextPromptSubmit::Add,
            ),
            (
                Label::ImportComparison,
                Label::ImportComparisonPrompt,
                Label::Import,
                TextPromptSubmit::Import {
                    run: Rc::new(Run::new()),
                },
            ),
        ] {
            let submission_kind = mem::discriminant(&submit);

            let import_identity = match &submit {
                TextPromptSubmit::Import { run } => Some(ptr::from_ref(run.as_ref())),
                _ => None,
            };

            let config = comparison_name_prompt_config(
                title,
                description,
                confirm,
                submit,
                DEFAULT_NAME.to_owned(),
                lang,
            );

            assert_eq!(config.title, resolve(title, lang));
            assert_eq!(config.description, resolve(description, lang));
            assert_eq!(config.label, resolve(Label::ComparisonName, lang));
            assert_eq!(config.confirm_label, resolve(confirm, lang));
            assert_eq!(config.default_value, DEFAULT_NAME);
            assert_eq!(mem::discriminant(&config.submit), submission_kind);

            for submission in [config.submit.clone(), config.submit] {
                if let TextPromptSubmit::Import { run } = submission {
                    // The dialog keeps its own submission for retries. Each
                    // command should refer to the same parsed document.
                    assert_eq!(Some(ptr::from_ref(run.as_ref())), import_identity);
                }
            }
        }

        let config = custom_variable_prompt_config(lang);
        assert_eq!(config.title, resolve(Label::AddVariable, lang));
        assert_eq!(config.description, resolve(Label::AddVariablePrompt, lang));
        assert_eq!(config.label, resolve(Label::Variable, lang));
        assert_eq!(config.confirm_label, resolve(Label::Add, lang));
        assert!(config.default_value.is_empty());
        assert!(matches!(config.submit, TextPromptSubmit::AddVariable));

        let config = goal_comparison_prompt_config(lang);
        assert_eq!(config.title, resolve(Label::GenerateGoalComparison, lang));
        assert_eq!(
            config.description,
            resolve(Label::GenerateGoalComparisonPrompt, lang)
        );
        assert_eq!(config.label, resolve(Label::Time, lang));
        assert_eq!(config.confirm_label, resolve(Label::Generate, lang));
        assert!(config.default_value.is_empty());
        assert!(matches!(config.submit, TextPromptSubmit::GenerateGoal));

        let config = rename_comparison_prompt_config(DEFAULT_NAME.to_owned(), lang);
        assert_eq!(config.title, resolve(Label::RenameComparison, lang));
        assert_eq!(
            config.description,
            format!("{} {DEFAULT_NAME}", resolve(Label::Current, lang))
        );
        assert_eq!(config.label, resolve(Label::NewName, lang));
        assert_eq!(config.confirm_label, resolve(Label::Rename, lang));
        assert_eq!(config.default_value, DEFAULT_NAME);
        assert!(matches!(
            config.submit,
            TextPromptSubmit::RenameComparison { old_name } if old_name == DEFAULT_NAME
        ));
    }
}

#[test]
fn copy_names_use_supplied_suffix_and_preserve_authored_content() {
    const NAME: &str = "  user: 比較 <tag>  ";

    for &lang in SUPPORTED_LANGUAGES {
        let suffix = resolve(Label::CopySuffix, lang);

        for (source, expected) in [
            (NAME.to_owned(), format!("{NAME}{suffix}")),
            (format!("{NAME}{suffix}"), format!("{NAME}{suffix} 2")),
            (format!("{NAME}{suffix} 2"), format!("{NAME}{suffix} 3")),
            (format!("{NAME}{suffix} 19"), format!("{NAME}{suffix} 20")),
            (
                format!("{NAME}{suffix} 4294967295"),
                format!("{NAME}{suffix} 4294967296"),
            ),
            (
                format!("{NAME}{suffix} {}", u64::MAX),
                format!("{NAME}{suffix} {}{suffix}", u64::MAX),
            ),
            (
                format!("{NAME}{suffix} many"),
                format!("{NAME}{suffix} many{suffix}"),
            ),
            (
                format!("{NAME}{suffix} 2 "),
                format!("{NAME}{suffix} 2 {suffix}"),
            ),
        ] {
            assert_eq!(next_copy_comparison_name(&source, lang), expected);
        }

        // A suffix from another language is caller content, not a signal to
        // rename or normalize an already authored comparison.
        let foreign_suffix = SUPPORTED_LANGUAGES
            .iter()
            .map(|&other| resolve(Label::CopySuffix, other))
            .find(|other| *other != suffix)
            .expect("the translation tables contain distinct copy suffixes");
        let foreign_name = format!("{NAME}{foreign_suffix} 2");

        assert_eq!(
            next_copy_comparison_name(&foreign_name, lang),
            format!("{foreign_name}{suffix}")
        );
    }
}
