//! Instance-owned editor language, persistent actions and parsing contracts.
//!
//! The parent provides CPU editors with explicit runtime dependencies. Tests keep
//! publishers alive, change no process state and dispatch no native popup or chooser
//! events; preference refresh must keep the mounted shell and editing models.

use crate::{
    localization::{Label, LiveLanguage, SUPPORTED_LANGUAGES, resolve},
    ui::{
        commands::SplitsEditorWindowCommand,
        windows::{
            WindowContent, WindowWidget,
            editors::splits::{
                comparisons::{build_cleaning_menu_entries, build_comparisons_menu_entries},
                controller::tests::{draft, window_with_language},
                metadata::build_game_icon_menu_entries,
                segments::{
                    SegmentCommand,
                    selection::{RunEditorStateExt, active_segment_index},
                },
                shell::action::SplitsEditorCommand,
            },
        },
    },
};
use livesplit_core::{Lang, RunEditor, TimeSpan, settings::ImageCache};
use livesplit_gui::{
    FontContext, WindowPresentation,
    accesskit::{Action, ActionRequest, Role, TreeId},
    graphics::text::FontMgr,
};

#[test]
fn every_segment_field_exposes_its_column_inside_its_own_row() {
    let mut language = LiveLanguage::new(Lang::English);
    let mut editor = window_with_language(&language);
    let original = "  Route {number} 日本語  ";
    let renamed = "  Δ {column}  ";
    editor.editor.add_comparison(original).unwrap();
    editor.editor.add_comparison("  ").unwrap();
    editor.editor.select_only(1);
    editor.editor.select_range(2);
    editor
        .editor
        .create_segment_group_from_selection(None::<String>)
        .unwrap();
    editor.rebuild_root();
    let fonts = FontContext::new(FontMgr::new());
    let mut comparison = original;
    for &lang in SUPPORTED_LANGUAGES {
        if matches!(lang, Lang::German) {
            editor.editor.rename_comparison(original, renamed).unwrap();
            comparison = renamed;
            editor.rebuild_root();
        }
        language.set(lang);
        editor.theme_changed();
        let (tree, _) = editor
            .accessibility_tree("fixture", &fonts, 1200.0, 700.0)
            .unwrap()
            .into_parts();
        let expected = [
            resolve(Label::SegmentName, lang),
            resolve(Label::SplitTime, lang),
            resolve(Label::SegmentTime, lang),
            resolve(Label::BestSegment, lang),
            comparison,
            resolve(Label::ComparisonTime, lang),
        ];
        let template = resolve(Label::NumberedRow, lang);
        assert_eq!(template.matches("{number}").count(), 1);
        let row_label = |number: usize| template.replace("{number}", &number.to_string());
        for (number, name) in [
            (1, "Start"),
            (3, "Subsplit A"),
            (4, "Subsplit B"),
            (5, "Finish"),
        ] {
            let (id, field) = tree
                .nodes
                .iter()
                .find(|(_, node)| node.role() == Role::TextInput && node.value() == Some(name))
                .unwrap();
            assert_eq!(field.label(), Some(expected[0]));
            let row = tree
                .nodes
                .iter()
                .find(|(_, node)| node.role() == Role::Group && node.children().contains(id))
                .unwrap();
            assert_eq!(row.1.label(), Some(row_label(number).as_str()));
            assert_eq!(row.1.description(), Some(name));
            let fields: Vec<_> = row
                .1
                .children()
                .iter()
                .filter_map(|id| {
                    let field = &tree.nodes.iter().find(|(child, _)| child == id).unwrap().1;
                    (field.role() == Role::TextInput).then(|| field.label().unwrap())
                })
                .collect();
            assert_eq!(fields, expected);
        }

        let group_label = row_label(2);
        let (_, group) = tree
            .nodes
            .iter()
            .find(|(_, node)| {
                node.role() == Role::Group && node.label() == Some(group_label.as_str())
            })
            .unwrap();
        let (_, name) = tree
            .nodes
            .iter()
            .find(|(id, node)| group.children().contains(id) && node.role() == Role::TextInput)
            .unwrap();
        assert_eq!(name.label(), Some(resolve(Label::GroupName, lang)));
        assert_eq!(group.description(), name.placeholder());
        assert_eq!(group.description(), Some("Subsplit B"));
    }
}

#[test]
fn live_editor_language_preserves_footer_focus_commands_and_instance_independence() {
    let fonts = FontContext::new(FontMgr::new());
    let mut language = LiveLanguage::new(Lang::English);
    let mut editor = window_with_language(&language);
    let independent_language = LiveLanguage::new(Lang::Japanese);
    let independent = window_with_language(&independent_language);
    let initial = editor
        .accessibility_tree("fixture", &fonts, 1000.0, 700.0)
        .expect("the CPU editor lays out")
        .into_parts();
    let cancel = initial
        .0
        .nodes
        .iter()
        .find(|(_, node)| {
            node.role() == Role::Button
                && node.label() == Some(resolve(Label::Cancel, Lang::English))
        })
        .expect("the persistent footer contains Cancel")
        .0;

    let request = |action| ActionRequest {
        action,
        target_tree: TreeId::ROOT,
        target_node: cancel,
        data: None,
    };

    editor.handle_accessibility_action(&initial.1[&cancel], &request(Action::Focus));

    for lang in SUPPORTED_LANGUAGES.iter().copied().chain([Lang::English]) {
        language.set(lang);
        editor.theme_changed();

        assert_eq!(
            editor.definition(None).title,
            resolve(Label::SplitsEditorTitle, lang)
        );

        assert_eq!(
            independent.definition(None).title,
            resolve(Label::SplitsEditorTitle, Lang::Japanese)
        );

        let (tree, paths) = editor
            .accessibility_tree("fixture", &fonts, 1000.0, 700.0)
            .expect("the refreshed editor lays out")
            .into_parts();
        assert_eq!(tree.focus, cancel);
        assert_eq!(paths[&cancel], initial.1[&cancel]);

        // Metadata fields identify themselves even when their value is empty.
        // A language change must refresh the label without adding a second hint.
        for (label, role) in [
            (Label::Game, Role::EditableComboBox),
            (Label::Category, Role::EditableComboBox),
            (Label::StartTimerAt, Role::TextInput),
            (Label::Attempts, Role::TextInput),
        ] {
            let (_, input) = tree
                .nodes
                .iter()
                .find(|(_, node)| node.role() == role && node.label() == Some(resolve(label, lang)))
                .expect("each metadata field exposes its visible label");
            assert_eq!(input.placeholder(), None);
        }

        assert_eq!(
            tree.nodes
                .iter()
                .find(|(id, _)| *id == cancel)
                .expect("the footer remains mounted")
                .1
                .label(),
            Some(resolve(Label::Cancel, lang))
        );

        for label in [
            Label::Icon,
            Label::SegmentName,
            Label::SplitTime,
            Label::SegmentTime,
            Label::BestSegment,
        ] {
            assert!(
                tree.nodes
                    .iter()
                    .any(|(_, node)| node.label() == Some(resolve(label, lang)))
            );
        }

        assert_eq!(
            editor.shell.timing_tabs.items(),
            [
                Label::RealTime,
                Label::GameTime,
                Label::Variables,
                Label::AutoSplitter
            ]
            .map(|label| resolve(label, lang))
        );

        // Dispatch through the real window boundary, without an application
        // router that would destroy the fixture after receiving CloseSplitsEditor.
        let update = editor.handle_accessibility_action(&paths[&cancel], &request(Action::Click));
        assert!(matches!(
            update.message,
            Some(SplitsEditorWindowCommand::Cancel)
        ));
        assert!(
            editor.metadata.game_icon_menu.entries() == build_game_icon_menu_entries(false, lang)
        );
        assert!(
            editor.comparisons.comparisons_menu.entries() == build_comparisons_menu_entries(lang)
        );
        assert!(editor.comparisons.cleaning_menu.entries() == build_cleaning_menu_entries(lang));
    }
}

#[test]
fn reader_refresh_preserves_selected_rows_shared_drafts_and_undo_history() {
    let mut language = LiveLanguage::new(Lang::English);
    let mut editor = window_with_language(&language);
    editor.handle_action(SplitsEditorCommand::Segments(
        SegmentCommand::SelectSegment(1),
    ));
    const GAME_DRAFT: &str = "  user.game ゲーム  ";
    const SEGMENT_DRAFT: &str = "  user.segment 比較  ";
    editor.metadata.game_name.with_field_mut(|field| {
        field.input.select_all();
        field.input.insert_text(GAME_DRAFT);
    });
    let segment_name = editor.segments.segment_rows[1].name.clone();
    segment_name.with_field_mut(|field| {
        field.input.select_all();
        field.input.insert_text(SEGMENT_DRAFT);
    });

    for &lang in SUPPORTED_LANGUAGES {
        language.set(lang);
        editor.theme_changed();
        assert_eq!(editor.metadata.game_name.text(), GAME_DRAFT);
        assert_eq!(editor.segments.segment_rows[1].name.text(), SEGMENT_DRAFT);
        assert_eq!(active_segment_index(&editor.editor_state()), 1);
        assert_eq!(editor.editor.run().segment(1).name(), "Subsplit A");
        // The model's undo history belongs to the portable editing engine; macOS
        // edits text natively (`livesplit_gui::text_input::NATIVE_EDITING`).
        #[cfg(not(target_os = "macos"))]
        segment_name.with_field_mut(|field| {
            assert!(field.input.undo());
            assert_eq!(field.input.text(), "Subsplit A");
            assert!(field.input.redo());
            assert_eq!(field.input.text(), SEGMENT_DRAFT);
        });
    }

    // The model's undo history belongs to the portable editing engine; macOS
    // edits text natively (`livesplit_gui::text_input::NATIVE_EDITING`).
    #[cfg(not(target_os = "macos"))]
    editor.metadata.game_name.with_field_mut(|field| {
        assert!(field.input.undo());
        assert_eq!(field.input.text(), "");
        assert!(field.input.redo());
        assert_eq!(field.input.text(), GAME_DRAFT);
    });
    let reopened = window_with_language(&language);

    assert_eq!(
        reopened.definition(None).title,
        resolve(Label::SplitsEditorTitle, language.get())
    );
}

#[test]
fn validation_commits_and_core_state_use_the_originating_language_reader() {
    let mut language = LiveLanguage::new(Lang::English);
    let mut editor = window_with_language(&language);

    for &lang in SUPPORTED_LANGUAGES {
        language.set(lang);

        for text in ["12.5", "12,5", "-1", "not a time", ""] {
            let parsed = TimeSpan::parse_opt_with_lang(text, lang);
            let valid = parsed
                .as_ref()
                .is_ok_and(|time| time.is_none_or(|time| time >= TimeSpan::zero()));
            draft(&editor.segments.segment_rows[0].split_time, text);
            editor.segments_edit().sync_segment_input_validation();

            // An unchanged empty field is valid even when no commit is needed.
            assert_eq!(
                editor.segments.segment_rows[0]
                    .split_time
                    .with_field_mut(|field| field.data.invalid),
                !valid
            );

            if valid {
                editor.segments_edit().commit_segment_drafts();

                assert_eq!(
                    editor
                        .editor
                        .run()
                        .segment(0)
                        .personal_best_split_time()
                        .real_time,
                    parsed.expect("valid inputs parsed successfully")
                );

                let oracle = RunEditor::new(editor.editor.run().clone())
                    .expect("the edited run remains valid");
                let expected = oracle.state(&mut ImageCache::new(), lang);
                let actual = editor.editor_state();

                assert_eq!(
                    actual
                        .segments()
                        .next()
                        .expect("fixture row exists")
                        .split_time,
                    expected
                        .segments()
                        .next()
                        .expect("oracle row exists")
                        .split_time
                );
            }
        }
    }
}
