//! Windowless navigation through the real Layout Editor. Each fixture owns its
//! preview and uses the ordinary accessibility, key and close command paths.

use crate::{
    localization::{Label, LiveLanguage, resolve},
    ui::{
        commands::LayoutEditorWindowCommand,
        settings_table::{SettingControl, SettingTextChrome},
        windows::{
            WindowContent, WindowWidget,
            editors::layout::{
                LayoutEditorAction, LayoutEditorCommand, LayoutEditorWindow, SettingsTab,
                tests::window,
            },
        },
    },
};
use livesplit_core::{Lang, Layout, settings::Value};
use livesplit_gui::{
    FontContext,
    accesskit::{Action, ActionRequest, Role, TreeId},
    graphics::text::FontMgr,
    input::Navigation,
    widgets::{Event, TextInputHandle},
};

#[track_caller]
fn select(editor: &mut LayoutEditorWindow, fonts: &FontContext, row: usize) {
    let (tree, paths) = editor
        .accessibility_tree("fixture", fonts, 500.0, 400.0)
        .unwrap()
        .into_parts();
    let (id, _) = tree
        .nodes
        .iter()
        .filter(|(_, n)| n.role() == Role::ListBoxOption)
        .nth(row)
        .unwrap();
    editor.handle_accessibility_action(
        &paths[id],
        &ActionRequest {
            action: Action::Click,
            target_tree: TreeId::ROOT,
            target_node: *id,
            data: None,
        },
    );
    assert_eq!(editor.active_settings_tab, SettingsTab::Component);
    assert_eq!(editor.selected_component, row);
}

#[track_caller]
fn step(editor: &mut LayoutEditorWindow, direction: Navigation, row: usize) {
    let result = editor.handle_event(Event::Navigate(direction));
    assert!(result.key_handled && result.needs_redraw && result.message.is_none());
    assert_eq!(editor.editor_state().selected_component as usize, row);
    assert_eq!(editor.component_list.selected(), Some(row));
}

#[test]
fn three_components_two_back_one_forward_and_a_new_branch_stay_in_one_window() {
    let fonts = FontContext::new(FontMgr::new());
    let language = LiveLanguage::new(Lang::English);
    let mut editor = window(&language, &fonts);
    let mut independent = window(&language, &fonts);
    select(&mut independent, &fonts, 3);

    for row in [1, 2, 3] {
        select(&mut editor, &fonts, row);
    }
    let (tree, paths) = editor
        .accessibility_tree("fixture", &fonts, 500.0, 400.0)
        .unwrap()
        .into_parts();
    let (cancel, _) = tree
        .nodes
        .iter()
        .find(|(_, n)| {
            n.role() == Role::Button && n.label() == Some(resolve(Label::Cancel, language.get()))
        })
        .unwrap();
    // A window command may arrive while another control has keyboard focus.
    // Moving the selection must not move that focus into the component list.
    editor.handle_accessibility_action(
        &paths[cancel],
        &ActionRequest {
            action: Action::Focus,
            target_tree: TreeId::ROOT,
            target_node: *cancel,
            data: None,
        },
    );
    for (direction, row) in [
        (Navigation::Back, 2),
        (Navigation::Back, 1),
        (Navigation::Forward, 2),
    ] {
        step(&mut editor, direction, row);
        let (tree, _) = editor
            .accessibility_tree("fixture", &fonts, 500.0, 400.0)
            .unwrap()
            .into_parts();
        assert_eq!(tree.focus, *cancel);
    }

    select(&mut editor, &fonts, 0);
    let availability = editor.definition(None).navigation;
    assert!(availability.back && !availability.forward);
    assert!(
        !editor
            .handle_event(Event::Navigate(Navigation::Forward))
            .needs_redraw
    );
    assert!(!editor.shared_layout.is_modified());
    assert_eq!(independent.selected_component, 3);
    step(&mut independent, Navigation::Back, 0);
    assert_eq!(independent.active_settings_tab, SettingsTab::Layout);
    assert_eq!(editor.selected_component, 0);
}

#[test]
fn the_window_describes_available_directions_without_adding_focus_stops() {
    let fonts = FontContext::new(FontMgr::new());
    let language = LiveLanguage::new(Lang::French);
    let mut editor = window(&language, &fonts);
    #[track_caller]
    fn check(editor: &mut LayoutEditorWindow, fonts: &FontContext, lang: Lang, description: Label) {
        let (tree, _) = editor
            .accessibility_tree("fixture", fonts, 500.0, 400.0)
            .unwrap()
            .into_parts();
        let (_, window) = tree
            .nodes
            .iter()
            .find(|(_, n)| n.role() == Role::Window)
            .unwrap();
        assert_eq!(window.description(), Some(resolve(description, lang)));
        assert!(tree.nodes.iter().all(|(_, n)| {
            n.role() != Role::Button
                || ![Label::Back, Label::Forward]
                    .iter()
                    .any(|&label| n.label() == Some(resolve(label, lang)))
        }));
    }

    let lang = language.get();
    check(&mut editor, &fonts, lang, Label::HistoryEmpty);
    select(&mut editor, &fonts, 1);
    select(&mut editor, &fonts, 2);
    check(&mut editor, &fonts, lang, Label::HistoryBack);
    step(&mut editor, Navigation::Back, 1);
    check(&mut editor, &fonts, lang, Label::HistoryBoth);
    step(&mut editor, Navigation::Back, 0);
    check(&mut editor, &fonts, lang, Label::HistoryForward);
}

#[test]
fn deletion_skips_obsolete_visits_and_reorder_follows_the_component() {
    let fonts = FontContext::new(FontMgr::new());
    let language = LiveLanguage::new(Lang::English);
    let mut editor = window(&language, &fonts);
    for row in [1, 2, 3] {
        select(&mut editor, &fonts, row);
    }
    step(&mut editor, Navigation::Back, 2);
    editor.handle_action(LayoutEditorAction::new(
        LayoutEditorCommand::RemoveComponent,
        language.reader(),
    ));
    // The old third row slid into the removed row. Its old Forward visit
    // now equals the current destination and must disappear as well.
    assert!(!editor.definition(None).navigation.forward);
    step(&mut editor, Navigation::Back, 1);
    editor.handle_action(LayoutEditorAction::new(
        LayoutEditorCommand::MoveComponentDown,
        language.reader(),
    ));
    step(&mut editor, Navigation::Forward, 1);
    step(&mut editor, Navigation::Back, 2);

    let size = editor.shared_layout.window_size();
    editor
        .shared_layout
        .replace(Layout::default_layout(language.get()), size);
    editor.document_replaced();
    assert_eq!(editor.definition(None).navigation, Default::default());
    assert_eq!(editor.active_settings_tab, SettingsTab::Layout);
}

#[track_caller]
fn numeric_field(editor: &mut LayoutEditorWindow) -> (usize, TextInputHandle<SettingTextChrome>) {
    let state = editor.editor_state();
    editor
        .setting_bindings
        .iter()
        .find_map(|binding| match &binding.control {
            SettingControl::Text { handle, .. }
                if matches!(
                    state.component_settings.fields[binding.index].value,
                    Value::UInt(_)
                ) =>
            {
                Some((binding.index, handle.clone()))
            }
            _ => None,
        })
        .expect("the timer component has a numeric size")
}

#[test]
fn raw_numeric_drafts_scroll_and_valid_edits_survive_navigation_until_apply_or_cancel() {
    let fonts = FontContext::new(FontMgr::new());
    let language = LiveLanguage::new(Lang::English);
    for apply in [false, true] {
        let mut editor = window(&language, &fonts);
        select(&mut editor, &fonts, 2);
        let (index, field) = numeric_field(&mut editor);
        let original = editor.editor_state().component_settings.fields[index]
            .value
            .clone();
        field.with_field_mut(|f| f.input.set_text_and_reset_history("-".into()));
        editor.action_buttons.scroll.restore(47.0);
        select(&mut editor, &fonts, 3);
        step(&mut editor, Navigation::Back, 2);
        editor
            .accessibility_tree("fixture", &fonts, 500.0, 400.0)
            .unwrap();
        assert_eq!(editor.action_buttons.scroll.offset(), 47.0);
        assert_eq!(numeric_field(&mut editor).1.text(), "-");
        assert!(!editor.shared_layout.is_modified());

        numeric_field(&mut editor)
            .1
            .with_field_mut(|f| f.input.set_text_and_reset_history("72".into()));
        step(&mut editor, Navigation::Forward, 3);
        step(&mut editor, Navigation::Back, 2);
        assert!(editor.editor_state().component_settings.fields[index].value == Value::UInt(72));
        let close = if apply {
            LayoutEditorCommand::ConfirmClose
        } else {
            LayoutEditorCommand::CancelClose
        };
        let result = editor.handle_action(LayoutEditorAction::new(close, language.reader()));
        assert!(
            matches!(result.message, Some(LayoutEditorWindowCommand::Close {apply: vote}) if vote == apply)
        );
        let shared = editor.shared_layout.clone();
        if apply {
            shared.close_editor_and_commit();
        } else {
            shared.close_editor_and_discard();
        }
        shared.open_editor();
        editor.with_open_editor(|e| e.select(2));
        assert!(
            editor.editor_state().component_settings.fields[index].value
                == if apply { Value::UInt(72) } else { original }
        );
    }
}
