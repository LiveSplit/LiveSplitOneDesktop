//! Windowless coverage of application-owned live dialog language delivery.
//!
//! These fixtures exercise real construction and accessibility routing, excluding
//! native windows, persistence and browser effects. Selections change only through
//! instance state; unrelated localization/appearance globals must remain untouched.

use crate::{
    app::{
        preferences::tests::*,
        windows::dispatch::{RoutedWindow, WindowCommand},
    },
    localization::{AutomaticLanguage, Label, SUPPORTED_LANGUAGES, locale, resolve},
    platform::dialog::BUTTON_ORDER,
    ui::{
        commands::{
            AboutWindowCommand, DialogContinuation, MessageDialogCommand, PromptDialogConfig,
            SumOfBestCleaningDecision, TextPromptCommand,
        },
        windows::{
            AboutWindow, DialogButtonConfig, DialogButtonLabel, QuestionDialogConfig,
            TextPromptDialogConfig, TextPromptSubmit, WindowContent, WindowWidget,
        },
    },
};
use livesplit_gui::{
    AccessibilityTreeState, FontContext, WindowPresentation,
    accesskit::{Action, ActionData, ActionRequest, Node, NodeId, Role, TreeId, TreeUpdate},
    graphics::text::FontMgr,
    widgets::Event,
};
use std::collections::HashMap;

// Logical sizes match production dialog definitions; layout needs no surface.
const DIALOG_WIDTH: f32 = 420.0;
const DIALOG_HEIGHT: f32 = 200.0;
type Tree = (TreeUpdate, HashMap<NodeId, Vec<usize>>);

#[track_caller]
fn tree(window: &mut dyn WindowContent, fonts: &FontContext) -> Tree {
    let title = window.definition(None).title;
    let state: AccessibilityTreeState = window
        .accessibility_tree(&title, fonts, DIALOG_WIDTH, DIALOG_HEIGHT)
        .expect("the in-memory dialog lays out using embedded fonts");
    state.into_parts()
}

/// Translations can wrap to a different number of visual lines. The controls
/// and their action paths must retain their identities across that reflow.
fn widget_paths(tree: &Tree) -> HashMap<NodeId, &[usize]> {
    tree.0
        .nodes
        .iter()
        .filter(|(_, node)| node.role() != Role::TextRun)
        .filter_map(|(id, _)| Some((*id, tree.1.get(id)?.as_slice())))
        .collect()
}

#[track_caller]
fn buttons(tree: &TreeUpdate) -> Vec<&str> {
    tree.nodes
        .iter()
        .filter(|(_, node)| node.role() == Role::Button)
        .map(|(_, node)| node.label().expect("dialog buttons have accessible names"))
        .collect()
}

#[track_caller]
fn node(tree: &TreeUpdate, role: Role, label: &str) -> NodeId {
    tree.nodes
        .iter()
        .find(|(_, node)| node.role() == role && node.label() == Some(label))
        .expect("the dialog contains the requested accessible control")
        .0
}

#[track_caller]
fn action(
    window: &mut dyn RoutedWindow,
    tree: &Tree,
    target: NodeId,
    action: Action,
    data: Option<ActionData>,
) -> Option<WindowCommand> {
    window
        .dispatch_accessibility_action(
            &tree.1[&target],
            &ActionRequest {
                action,
                target_tree: TreeId::ROOT,
                target_node: target,
                data,
            },
        )
        .message
}

fn question() -> QuestionDialogConfig {
    QuestionDialogConfig {
        title: "fixture.title".into(),
        description: "fixture.body".into(),
        buttons: [
            DialogButtonLabel::Yes,
            DialogButtonLabel::No,
            DialogButtonLabel::Cancel,
        ]
        .into_iter()
        .zip([
            SumOfBestCleaningDecision::Apply,
            SumOfBestCleaningDecision::Skip,
            SumOfBestCleaningDecision::Cancel,
        ])
        .map(|(label, decision)| {
            DialogButtonConfig::new(
                label,
                Some(DialogContinuation::RespondSumOfBestCleaning(decision)),
            )
        })
        .collect(),
        default_button: 1,
        cancel_button: Some(2),
    }
}

#[track_caller]
fn question_buttons(lang: Lang) -> Vec<&'static str> {
    let config = question();
    // Localization must preserve the platform's visual order as well as the
    // original response identities. The policy has separate native-order tests.
    BUTTON_ORDER
        .indices(
            config.buttons.len(),
            config.default_button,
            config.cancel_button,
        )
        .map(|index| config.buttons[index].label.resolve(lang))
        .collect()
}

#[test]
fn message_and_question_buttons_follow_previews_and_restore_without_replacing_focus() {
    let fonts = FontContext::new(FontMgr::new());
    let mut app = application(Config::default());
    let owner = add_dialog(&mut app);
    app.open_question_dialog(owner, question());
    let existing = WindowKey::new(app.next_dialog_key - 1);

    let initial = tree(
        app.dialogs
            .get_mut(&existing)
            .expect("question opened")
            .as_mut(),
        &fonts,
    );

    let focused = node(&initial.0, Role::Button, resolve(Label::No, Lang::English));

    assert!(
        action(
            app.dialogs
                .get_mut(&existing)
                .expect("question remains open")
                .as_mut(),
            &initial,
            focused,
            Action::Focus,
            None
        )
        .is_none()
    );

    for &lang in SUPPORTED_LANGUAGES {
        app.ui_state
            .set_preferences(Some(lang), ThemePreference::Dark);
        app.open_question_dialog(owner, question());
        let newly_opened = WindowKey::new(app.next_dialog_key - 1);

        let message = tree(
            app.dialogs
                .get_mut(&owner)
                .expect("message remains open")
                .as_mut(),
            &fonts,
        );

        assert_eq!(buttons(&message.0), [resolve(Label::Ok, lang)]);

        for key in [existing, newly_opened] {
            let dialog = app.dialogs.get_mut(&key).expect("question remains open");
            let current = tree(dialog.as_mut(), &fonts);
            assert_eq!(buttons(&current.0), question_buttons(lang));
            assert_eq!(dialog.definition(None).title, "fixture.title");

            assert!(current.0.nodes.iter().any(
                |(_, node)| node.role() == Role::Label && node.value() == Some("fixture.body")
            ));

            if key == existing {
                assert_eq!(current.0.focus, focused);
                assert_eq!(current.1, initial.1);
            }

            // Every translated row still routes its own index to the configured
            // continuation; accessibility clicks avoid activation timing/OS input.
            for (label, expected) in [Label::Yes, Label::No, Label::Cancel].into_iter().zip([
                SumOfBestCleaningDecision::Apply,
                SumOfBestCleaningDecision::Skip,
                SumOfBestCleaningDecision::Cancel,
            ]) {
                let target = node(&current.0, Role::Button, resolve(label, lang));

                assert!(
                    matches!(action(dialog.as_mut(), &current, target, Action::Click, None),
                    Some(WindowCommand::MessageDialog(MessageDialogCommand { dialog, next: Some(DialogContinuation::RespondSumOfBestCleaning(decision)) }))
                    if dialog == key && decision == expected)
                );
            }
        }

        app.ui_state.restore_from_config(&Config::default());

        for key in [existing, newly_opened] {
            let restored = tree(
                app.dialogs
                    .get_mut(&key)
                    .expect("question remains open")
                    .as_mut(),
                &fonts,
            );

            assert_eq!(buttons(&restored.0), question_buttons(Lang::English));
        }
    }
}

#[test]
fn prompt_and_about_keep_custom_content_while_actions_follow_their_application() {
    let fonts = FontContext::new(FontMgr::new());
    let mut app = application(Config::default());
    let owner = add_dialog(&mut app);

    app.open_prompt_dialog(
        owner,
        PromptDialogConfig::Text(TextPromptDialogConfig {
            title: "fixture.prompt".into(),
            description: "fixture.description".into(),
            label: "fixture.input".into(),
            default_value: "fixture.original".into(),
            confirm_label: "fixture.confirm".into(),
            submit: TextPromptSubmit::AddVariable,
        }),
    );

    let prompt = WindowKey::new(app.next_dialog_key - 1);

    let mut about = AboutWindow::new(
        app.ui_state.language.reader(),
        app.ui_state.appearance.reader(),
        app.controls.popups.clone(),
        app.controls.rich_clipboard.clone(),
        None,
    );

    about.handle_event(Event::Focused(true));
    let initial_about = tree(&mut about, &fonts);
    let mut other = application(Config::default());
    other
        .ui_state
        .set_preferences(Some(Lang::Japanese), ThemePreference::Dark);
    let other_dialog = add_dialog(&mut other);

    let initial = tree(
        app.dialogs
            .get_mut(&prompt)
            .expect("prompt opened")
            .as_mut(),
        &fonts,
    );

    let input = node(&initial.0, Role::TextInput, "fixture.input");
    let dialog = app.dialogs.get_mut(&prompt).expect("prompt remains open");
    dialog.dispatch_event(Event::Focused(true));

    assert!(
        action(
            dialog.as_mut(),
            &initial,
            input,
            Action::SetValue,
            Some(ActionData::Value("fixture.edited".into()))
        )
        .is_none()
    );

    for &lang in SUPPORTED_LANGUAGES {
        app.ui_state
            .set_preferences(Some(lang), ThemePreference::Light);
        let dialog = app.dialogs.get_mut(&prompt).expect("prompt remains open");
        let current = tree(dialog.as_mut(), &fonts);

        assert_eq!(
            buttons(&current.0),
            BUTTON_ORDER.pair("fixture.confirm", resolve(Label::Cancel, lang))
        );

        assert_eq!(current.0.focus, input);
        assert_eq!(current.1, initial.1);
        let input_node: &Node = &current
            .0
            .nodes
            .iter()
            .find(|(id, _)| *id == input)
            .expect("input keeps its identity")
            .1;
        assert_eq!(input_node.value(), Some("fixture.edited"));
        assert_eq!(dialog.definition(None).title, "fixture.prompt");
        let confirm = node(&current.0, Role::Button, "fixture.confirm");

        assert!(
            matches!(action(dialog.as_mut(), &current, confirm, Action::Click, None),
            Some(WindowCommand::TextPrompt(TextPromptCommand::Submit { dialog, submit: TextPromptSubmit::AddVariable, text }))
            if dialog == prompt && text == "fixture.edited")
        );

        let cancel = node(&current.0, Role::Button, resolve(Label::Cancel, lang));

        assert!(
            matches!(action(dialog.as_mut(), &current, cancel, Action::Click, None),
            Some(WindowCommand::TextPrompt(TextPromptCommand::Close(key))) if key == prompt)
        );

        about.theme_changed();
        let about_tree = tree(&mut about, &fonts);
        assert_eq!(about_tree.0.focus, initial_about.0.focus);
        assert_eq!(widget_paths(&about_tree), widget_paths(&initial_about));
        assert_eq!(buttons(&about_tree.0), [resolve(Label::Ok, lang)]);

        let description = resolve(Label::AboutDescription, lang);
        assert!(about_tree.0.nodes.iter().any(
            |(_, node)| node.label() == Some(description) || node.value() == Some(description)
        ));
        node(
            &about_tree.0,
            Role::Link,
            resolve(Label::AboutViewSource, lang),
        );
        if crate::ui::windows::about::project::HEAD.is_some() {
            node(
                &about_tree.0,
                Role::Link,
                &format!(
                    "{} {}",
                    resolve(Label::AboutVersionPrefix, lang),
                    crate::ui::windows::about::project::BUILD_DATE
                ),
            );
        }

        assert_eq!(
            about.definition(None).title,
            format!(
                "{} {}",
                resolve(Label::About, lang),
                resolve(Label::MainWindowTitle, lang)
            )
        );

        let close = node(&about_tree.0, Role::Button, resolve(Label::Ok, lang));
        assert!(matches!(
            action(&mut about, &about_tree, close, Action::Click, None),
            Some(WindowCommand::About(AboutWindowCommand::Close))
        ));

        let independent = tree(
            other
                .dialogs
                .get_mut(&other_dialog)
                .expect("independent message remains open")
                .as_mut(),
            &fonts,
        );

        assert_eq!(
            buttons(&independent.0),
            [resolve(Label::Ok, Lang::Japanese)]
        );
    }

    app.ui_state.restore_from_config(&Config::default());

    let restored = tree(
        app.dialogs
            .get_mut(&prompt)
            .expect("prompt remains open")
            .as_mut(),
        &fonts,
    );

    assert_eq!(
        buttons(&restored.0),
        BUTTON_ORDER.pair("fixture.confirm", resolve(Label::Cancel, Lang::English))
    );
}

#[test]
fn automatic_selection_and_retained_readers_keep_instance_owned_values() {
    let mut state =
        AppUiState::from_config(&Config::default(), AutomaticLanguage::new(|| Lang::English));
    let existing = state.language.reader();

    for &lang in SUPPORTED_LANGUAGES {
        state.set_preferences(Some(lang), ThemePreference::Dark);
        assert_eq!(locale(existing.get()), locale(lang));
        assert_eq!(locale(state.language.reader().get()), locale(lang));
    }

    state.set_preferences(None, ThemePreference::Light);
    assert!(state.selected_language.is_none());
    assert_eq!(locale(existing.get()), locale(Lang::English));
    state.set_preferences(Some(Lang::English), ThemePreference::Light);
    assert!(state.selected_language.is_some());
    assert_eq!(locale(existing.get()), locale(Lang::English));
    drop(state);
    // Readers own only their last published value, not the application. A new
    // owner must not repoint a retained handle or borrow its language implicitly.
    let mut new_state =
        AppUiState::from_config(&Config::default(), AutomaticLanguage::new(|| Lang::English));
    new_state.set_preferences(Some(Lang::German), ThemePreference::Dark);
    assert_eq!(locale(existing.get()), locale(Lang::English));
}
