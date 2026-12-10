//! Run-editor commits through accessibility, keyboard traversal and editor commands.
//!
//! Real retained fields and command routing keep visible drafts separate from
//! core state until blur or an editor action commits them. CPU layout supplies the
//! accessibility paths; these tests own no native windows or desktop resources.

use crate::{
    localization::{Label, LiveLanguage, resolve},
    ui::{
        commands::{PromptDialogConfig, SplitsEditorWindowCommand},
        windows::{
            WindowContent, WindowWidget,
            editors::splits::{
                SplitsEditorWindow,
                comparisons::ComparisonHeaderMenuAction,
                controller::tests::{draft, window, window_with_run_and_appearance_reader},
                segments::selection::{RunEditorStateExt, active_segment_index},
                shell::action::{SplitsEditorCommand, SplitsEditorTab},
            },
        },
    },
};
use livesplit_core::{Lang, Run, Segment, TimeSpan, TimingMethod};
use livesplit_gui::{
    FontContext, PopupResult, PopupSourceId, PopupValue,
    accesskit::{Action, ActionData, ActionRequest, Role, TextPosition, TextSelection, TreeId},
    graphics::text::FontMgr,
    theme::{Appearance, LiveAppearance},
    widgets::Update,
};

#[test]
fn tabbing_from_a_split_selects_the_recalculated_segment_time() {
    use livesplit_gui::{text_input::EditCommand, widgets::Event};

    let lang = Lang::English;
    let fonts = FontContext::new(FontMgr::new());
    for previous in [None, Some(TimeSpan::from_seconds(10.0))] {
        let mut run = Run::new();
        let mut first = Segment::new("Start");
        first.personal_best_split_time_mut().real_time = previous;
        run.push_segment(first);
        let mut last = Segment::new("Finish");
        last.personal_best_split_time_mut().real_time = Some(TimeSpan::from_seconds(30.0));
        run.push_segment(last);
        run.mark_as_unmodified();
        let mut editor = window_with_run_and_appearance_reader(
            run,
            &LiveLanguage::new(lang),
            LiveAppearance::new(Appearance::Dark).reader(),
        );
        let (tree, paths) = editor
            .accessibility_tree("fixture", &fonts, 1000.0, 700.0)
            .unwrap()
            .into_parts();
        let split = tree
            .nodes
            .iter()
            .find(|(_, node)| {
                node.role() == Role::TextInput
                    && node.label() == Some(editor.resolve(Label::SplitTime))
            })
            .unwrap()
            .0;
        let segment = editor.segments.segment_rows[0].segment_time.clone();
        let original_segment = segment.text();
        for value in ["1", "12"] {
            editor.handle_accessibility_action(
                &paths[&split],
                &ActionRequest {
                    action: Action::SetValue,
                    target_tree: TreeId::ROOT,
                    target_node: split,
                    data: Some(ActionData::Value(value.into())),
                },
            );
            assert_eq!(editor.segments.segment_rows[0].split_time.text(), value);
            assert_eq!(
                editor.run().segment(0).personal_best_split_time().real_time,
                previous
            );
            assert_eq!(segment.text(), original_segment);
            assert!(!editor.run().has_been_modified());
        }

        editor.handle_event(Event::Edit {
            command: EditCommand::NextField { backwards: false },
            repeat: false,
            kill_buffer: &Default::default(),
            viewport: None,
        });
        assert_eq!(
            editor.run().segment(0).personal_best_split_time().real_time,
            Some(TimeSpan::from_seconds(12.0))
        );
        assert_eq!(
            TimeSpan::parse(&editor.segments.segment_rows[1].segment_time.text(), lang).unwrap(),
            TimeSpan::from_seconds(18.0)
        );
        segment.with_field_mut(|field| {
            assert_eq!(
                TimeSpan::parse(field.input.text(), lang).unwrap(),
                TimeSpan::from_seconds(12.0)
            );
            assert_eq!(
                field.input.selected_text().as_deref(),
                Some(field.input.text())
            );
        });

        // The portable editor delivers committed typing to this selection.
        // AppKit edits its native text view using the selection checked above.
        #[cfg(not(target_os = "macos"))]
        {
            use livesplit_gui::input::Ime;
            editor.handle_event(Event::Ime(Ime::Commit("9".into())));
            assert_eq!(segment.text(), "9");
            assert_eq!(
                editor.run().segment(0).personal_best_split_time().real_time,
                Some(TimeSpan::from_seconds(12.0))
            );
        }
    }
}

#[test]
fn equivalent_segment_times_leave_saved_splits_clean() {
    for (lang, spelling) in [(Lang::English, "0:12.5000"), (Lang::German, "0:12,5000")] {
        let time = TimeSpan::from_seconds(12.5);
        let mut segment = Segment::new("Finish");
        segment.personal_best_split_time_mut().real_time = Some(time);
        segment.best_segment_time_mut().real_time = Some(time);
        segment.comparison_mut("Race").real_time = Some(time);
        let mut run = Run::new();
        run.add_custom_comparison("Race").unwrap();
        run.push_segment(segment);
        run.mark_as_unmodified();
        let mut editor = window_with_run_and_appearance_reader(
            run,
            &LiveLanguage::new(lang),
            LiveAppearance::new(Appearance::Dark).reader(),
        );
        let row = editor.segments.segment_rows[0].clone();
        for cell in [
            row.split_time,
            row.segment_time,
            row.best_segment_time,
            row.comparison_times[0].clone(),
        ] {
            draft(&cell, spelling);
            editor.apply_non_action_update(Update::none());
            assert!(!editor.run().has_been_modified());
            assert_eq!(TimeSpan::parse(&cell.text(), lang).unwrap(), time);
        }
    }
}

#[test]
fn an_explicit_segment_time_edit_uses_the_full_precision_of_both_drafts() {
    // Changing the split also derives the first segment's duration. A second
    // explicit edit to that duration must have the same effect in either spelling,
    // even if it happens to match the freshly derived time at display precision.
    for segment_time in ["12.34", "0:12.3400", " 12.34 "] {
        let mut editor = window();
        let row = &editor.segments.segment_rows[0];
        draft(&row.split_time, "12.345678");
        draft(&row.segment_time, segment_time);
        editor.apply_non_action_update(Update::none());

        assert_eq!(
            editor.run().segment(0).personal_best_split_time().real_time,
            Some(TimeSpan::parse(segment_time.trim(), Lang::English).unwrap())
        );
    }
}

#[test]
fn accessibility_can_edit_a_custom_variable_by_its_authored_name() {
    let mut editor = window();
    let names = ["  Route α", "変数  "];
    for name in names {
        editor.editor.add_custom_variable(name);
    }
    editor.shell.active_tab = SplitsEditorTab::Variables;
    editor.rebuild_root();
    let (tree, paths) = editor
        .accessibility_tree("fixture", &FontContext::new(FontMgr::new()), 1000.0, 700.0)
        .unwrap()
        .into_parts();
    for (name, value) in names.into_iter().zip(["A", "B"]) {
        let (id, _) = tree
            .nodes
            .iter()
            .find(|(_, node)| node.role() == Role::TextInput && node.label() == Some(name))
            .expect("each variable must name its editable value");
        editor.handle_accessibility_action(
            &paths[id],
            &ActionRequest {
                action: Action::SetValue,
                target_tree: TreeId::ROOT,
                target_node: *id,
                data: Some(ActionData::Value(value.into())),
            },
        );
        assert_eq!(
            editor.run().metadata().custom_variable(name).unwrap().value,
            value
        );
    }
}

#[test]
fn all_visible_custom_variable_values_survive_a_tab_change_and_apply() {
    #[track_caller]
    fn edit(editor: &SplitsEditorWindow, values: [(&str, &str); 2]) {
        for (name, value) in values {
            let row = editor
                .variables
                .variable_rows
                .iter()
                .find(|row| row.name.as_ref() == name)
                .unwrap();
            row.value
                .with_field_mut(|field| field.input.set_text_and_reset_history(value.into()));
        }
    }

    #[track_caller]
    fn assert_values(run: &Run, values: [(&str, &str); 2]) {
        for (name, value) in values {
            assert_eq!(run.metadata().custom_variable(name).unwrap().value, value);
        }
    }

    let mut editor = window();
    for name in ["Route", "Player"] {
        editor.editor.add_custom_variable(name);
    }
    editor.rebuild_root();
    let edit_tab = SplitsEditorTab::Variables.index(editor.speedrun_com.enabled());
    let time_tab = SplitsEditorTab::RealTime.index(editor.speedrun_com.enabled());
    editor.shell.timing_tabs.set_selected(edit_tab);
    editor.apply_non_action_update(Update::none());

    // Both fields can change before the controller receives its next event.
    let initial = [("Route", "A"), ("Player", "B")];
    edit(&editor, initial);
    editor.apply_non_action_update(Update::none());
    assert_values(editor.run(), initial);

    let revised = [("Route", ""), ("Player", "  C  ")];
    edit(&editor, revised);
    editor.shell.timing_tabs.set_selected(time_tab);
    editor.apply_non_action_update(Update::none());
    assert_values(editor.run(), revised);

    editor.shell.timing_tabs.set_selected(edit_tab);
    editor.apply_non_action_update(Update::none());
    let final_values = [("Route", "D"), ("Player", "É")];
    edit(&editor, final_values);
    let update = editor.handle_action(SplitsEditorCommand::ConfirmClose);
    let Some(SplitsEditorWindowCommand::Apply { run }) = update.message else {
        panic!("OK must return the edited run");
    };
    assert_values(&run, final_values);
}

#[test]
fn a_blur_batch_keeps_newer_and_unsubmitted_edits_in_the_grid() {
    let mut editor = window();
    let rows = &editor.segments.segment_rows;
    // Both blurs can be waiting when the controller next runs. A later edit
    // to one of those cells and a draft in a third field are still in progress.
    draft(&rows[0].name, "First version");
    rows[0].name.with_field_mut(|field| {
        field.input.select_all();
        field.input.insert_text("Second version");
    });
    draft(&rows[1].split_time, "21");
    rows[2].name.with_field_mut(|field| {
        field.input.set_text_and_reset_history("Checkpoint".into());
    });

    editor.apply_non_action_update(Update::none());
    assert_eq!(editor.run().segment(0).name(), "First version");
    assert_eq!(
        editor.run().segment(1).personal_best_split_time().real_time,
        Some(TimeSpan::from_seconds(21.0))
    );
    assert_eq!(editor.run().segment(2).name(), "Subsplit B");
    assert_eq!(
        editor.segments.segment_rows[0].name.text(),
        "Second version"
    );
    assert_eq!(editor.segments.segment_rows[2].name.text(), "Checkpoint");

    // macOS owns undo in its native text view. The portable editing engine
    // exposes the same history directly in this windowless fixture.
    #[cfg(not(target_os = "macos"))]
    editor.segments.segment_rows[0]
        .name
        .with_field_mut(|field| {
            assert!(field.input.undo());
            assert_eq!(field.input.text(), "First version");
            assert!(field.input.redo());
        });

    editor.segments_edit().commit_segment_drafts();
    assert_eq!(editor.run().segment(0).name(), "Second version");
    assert_eq!(editor.run().segment(2).name(), "Checkpoint");
}

#[test]
fn comparison_header_actions_preserve_drafts_under_the_original_column_names() {
    for action in [
        ComparisonHeaderMenuAction::Remove,
        ComparisonHeaderMenuAction::Copy,
        ComparisonHeaderMenuAction::Rename,
    ] {
        let mut editor = window();
        for name in ["Disposable", "Route"] {
            editor.editor.add_comparison(name).unwrap();
        }
        editor.rebuild_root();

        // An unfocused edit can precede a context-menu action without a left
        // click or blur. Removing the first column also shifts Route's index.
        let row = &editor.segments.segment_rows[1];
        row.name
            .with_field_mut(|field| field.input.set_text_and_reset_history("Checkpoint".into()));
        row.comparison_times[1]
            .with_field_mut(|field| field.input.set_text_and_reset_history("17".into()));

        let id = PopupValue::Menu(action.id());
        editor.popup_result(&PopupResult::new(PopupSourceId::new(), id.clone()));
        assert_ne!(editor.run().segment(1).name(), "Checkpoint");

        let target = match action {
            ComparisonHeaderMenuAction::Remove => "Disposable",
            _ => "Route",
        };
        editor
            .comparisons
            .comparison_header_menu_name
            .replace(Some(target.into()));
        let result = PopupResult::new(editor.comparisons.comparison_header_menu_source.clone(), id);
        let update = editor.popup_result(&result);
        let name = match action {
            ComparisonHeaderMenuAction::Rename => {
                let Some(SplitsEditorWindowCommand::OpenPromptDialog(PromptDialogConfig::Text(
                    config,
                ))) = update.message
                else {
                    panic!("Rename must open the naming prompt");
                };
                editor
                    .submit_text_prompt(config.submit, "Renamed".into())
                    .unwrap();
                "Renamed".into()
            }
            ComparisonHeaderMenuAction::Copy => {
                format!("Route{}", editor.resolve(Label::CopySuffix))
            }
            ComparisonHeaderMenuAction::Remove => {
                assert!(!editor.run().comparisons().any(|name| name == "Disposable"));
                "Route".into()
            }
        };

        let row = editor.run().segment(1);
        assert_eq!(row.name(), "Checkpoint");
        assert_eq!(
            row.comparison(&name).real_time,
            Some(TimeSpan::from_seconds(17.0))
        );
        assert_eq!(row.comparison(&name).game_time, None);
    }
}

#[test]
fn switching_timing_tabs_commits_the_outgoing_methods_split_time() {
    let mut editor = window();
    let fonts = FontContext::new(FontMgr::new());

    for (tab, method, value) in [
        (Label::GameTime, TimingMethod::RealTime, "23"),
        (Label::RealTime, TimingMethod::GameTime, "19"),
    ] {
        let (tree, paths) = editor
            .accessibility_tree("fixture", &fonts, 1000.0, 700.0)
            .unwrap()
            .into_parts();
        let (id, _) = tree
            .nodes
            .iter()
            .find(|(_, node)| node.role() == Role::Tab && node.label() == Some(editor.resolve(tab)))
            .unwrap();
        editor.segments.segment_rows[0]
            .split_time
            .with_field_mut(|field| {
                field.input.set_text_and_reset_history(value.into());
            });
        assert_eq!(
            editor.run().segment(0).personal_best_split_time()[method],
            None
        );
        editor.handle_accessibility_action(
            &paths[id],
            &ActionRequest {
                action: Action::Click,
                target_tree: TreeId::ROOT,
                target_node: *id,
                data: None,
            },
        );
        assert_ne!(editor.editor.selected_timing_method(), method);
    }
    let times = editor.run().segment(0).personal_best_split_time();
    assert_eq!(times.real_time, Some(TimeSpan::from_seconds(23.0)));
    assert_eq!(times.game_time, Some(TimeSpan::from_seconds(19.0)));
}

#[test]
fn placing_an_accessible_caret_selects_the_row_before_typing() {
    let mut editor = window();
    let fonts = FontContext::new(FontMgr::new());
    let (tree, paths) = editor
        .accessibility_tree("fixture", &fonts, 1000.0, 700.0)
        .unwrap()
        .into_parts();
    let (id, _) = tree
        .nodes
        .iter()
        .find(|(_, node)| node.role() == Role::TextInput && node.value() == Some("Subsplit B"))
        .unwrap();
    let caret = TextPosition {
        node: *id,
        character_index: 3,
    };
    editor.handle_accessibility_action(
        &paths[id],
        &ActionRequest {
            action: Action::SetTextSelection,
            target_tree: TreeId::ROOT,
            target_node: *id,
            data: Some(ActionData::SetTextSelection(TextSelection {
                anchor: caret,
                focus: caret,
            })),
        },
    );

    assert_eq!(active_segment_index(&editor.editor_state()), 2);
    assert_eq!(
        editor
            .accessibility_tree("fixture", &fonts, 1000.0, 700.0)
            .unwrap()
            .into_parts()
            .0
            .focus,
        *id
    );
    editor.segments.segment_rows[2]
        .name
        .with_field_mut(|field| {
            assert_eq!(field.input.anchor(), caret.character_index);
            assert!(!field.input.has_selection());
        });
    assert_eq!(editor.run().segment(2).name(), "Subsplit B");
}

#[test]
fn accessible_edits_focus_the_addressed_cell_and_commit_the_previous_row() {
    let mut editor = window();
    let fonts = FontContext::new(FontMgr::new());
    let (tree, paths) = editor
        .accessibility_tree("fixture", &fonts, 1000.0, 700.0)
        .expect("the real editor lays out without a native window")
        .into_parts();
    let edits = [("Start", "Segmenté日本語"), ("Subsplit A", "Second â")];

    for (index, (original, replacement)) in edits.into_iter().enumerate() {
        let (id, _) = tree
            .nodes
            .iter()
            .find(|(_, node)| node.role() == Role::TextInput && node.value() == Some(original))
            .expect("the segment input is exposed to accessibility");

        editor.handle_accessibility_action(
            &paths[id],
            &ActionRequest {
                action: Action::SetValue,
                target_tree: TreeId::ROOT,
                target_node: *id,
                data: Some(ActionData::Value(replacement.into())),
            },
        );
        let (after, _) = editor
            .accessibility_tree("fixture", &fonts, 1000.0, 700.0)
            .unwrap()
            .into_parts();
        assert_eq!(after.focus, *id);
        let state = editor.editor_state();
        assert_eq!(active_segment_index(&state), index);
        assert_eq!(
            state
                .segments()
                .filter(|segment| segment.selected.is_selected_or_active())
                .count(),
            1
        );
        assert_eq!(editor.run().segment(index).name(), original);
    }

    // Moving to the second cell submitted the first. OK still has to submit
    // the second one even if the accessibility client never sends a blur.
    assert_eq!(editor.editor.run().segment(0).name(), edits[0].1);
    assert_eq!(editor.editor.run().segment(1).name(), edits[1].0);
    let (ok, _) = tree
        .nodes
        .iter()
        .find(|(_, node)| {
            node.role() == Role::Button && node.label() == Some(resolve(Label::Ok, Lang::English))
        })
        .expect("the editor exposes its localized OK action");

    let update = editor.handle_accessibility_action(
        &paths[ok],
        &ActionRequest {
            action: Action::Click,
            target_tree: TreeId::ROOT,
            target_node: *ok,
            data: None,
        },
    );

    let Some(SplitsEditorWindowCommand::Apply { run, .. }) = update.message else {
        panic!("OK must publish the edited run");
    };
    assert_eq!(run.segment(0).name(), edits[0].1);
    assert_eq!(run.segment(1).name(), edits[1].1);
    assert_eq!(run.segment(2).name(), "Subsplit B");
}

#[test]
fn navigating_timing_tabs_keeps_edits_with_their_original_method() {
    use livesplit_gui::{
        input::Navigation,
        widgets::{Event, Widget},
    };

    let mut editor = window();
    draft(
        &editor.segments.segment_rows[1].best_segment_time,
        "unfinished",
    );
    draft(&editor.segments.segment_rows[0].split_time, "12");
    editor
        .shell
        .timing_tabs
        .set_selected(SplitsEditorTab::GameTime.index(editor.speedrun_com.enabled()));
    editor.apply_non_action_update(Update::none());
    draft(&editor.segments.segment_rows[0].split_time, "9");

    // Changing the selected tab programmatically does not focus the strip.
    // Traversing those same tabs must preserve that input modality.
    assert!(!editor.shell.root.has_focus());
    for (direction, expected) in [
        (Navigation::Back, TimingMethod::RealTime),
        (Navigation::Forward, TimingMethod::GameTime),
    ] {
        let result = editor.handle_event(Event::Navigate(direction));
        assert!(result.needs_redraw && result.message.is_none());
        assert_eq!(editor.editor.selected_timing_method(), expected);
        assert!(!editor.shell.root.has_focus());
        assert_eq!(
            editor.segments.segment_rows[1].best_segment_time.text() == "unfinished",
            expected == TimingMethod::RealTime
        );
    }
    let Some(SplitsEditorWindowCommand::Apply { run }) = editor
        .handle_action(SplitsEditorCommand::ConfirmClose)
        .message
    else {
        panic!("Apply returns the session's edited run");
    };
    let time = run.segment(0).personal_best_split_time();
    assert_eq!(time.real_time, Some(TimeSpan::from_seconds(12.0)));
    assert_eq!(time.game_time, Some(TimeSpan::from_seconds(9.0)));
}

#[test]
fn removing_the_active_rules_tab_restores_the_surviving_timing_draft() {
    let mut editor = window();
    editor.configure_speedrun_com(true);
    let cell = editor.segments.segment_rows[0].split_time.clone();
    draft(&cell, "unfinished");
    editor
        .shell
        .timing_tabs
        .set_selected(SplitsEditorTab::Rules.index(true));
    editor.apply_non_action_update(Update::none());
    assert!(editor.shell.active_tab == SplitsEditorTab::Rules);

    editor.configure_speedrun_com(false);
    assert!(editor.shell.active_tab == SplitsEditorTab::RealTime);
    assert_eq!(cell.text(), "unfinished");
    assert_eq!(editor.definition(None).navigation, Default::default());
}
