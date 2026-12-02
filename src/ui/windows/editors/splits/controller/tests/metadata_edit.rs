//! Numeric metadata edits through the splits editor's ordinary input update.
//! The fixtures start with a saved run and a live language reader so a change
//! in presentation can be distinguished from a change to the run on disk.

use crate::{
    localization::{Label, LiveLanguage, SUPPORTED_LANGUAGES, resolve},
    ui::windows::{
        WindowContent, WindowWidget,
        editors::splits::{
            SplitsEditorWindow, controller::tests::window_with_run_and_appearance_reader,
        },
    },
};
use livesplit_core::{Lang, Run, Segment, TimeSpan};
use livesplit_gui::{
    FontContext, WindowPresentation,
    accesskit::{Action, ActionData, ActionRequest, Invalid, Live, Role, TreeId},
    graphics::text::FontMgr,
    theme::{Appearance, LiveAppearance},
    widgets::{TextInputChrome, Update},
};

#[track_caller]
fn saved_editor(language: &LiveLanguage, offset: TimeSpan) -> SplitsEditorWindow {
    let mut run = Run::new();
    run.push_segment(Segment::new("Finish"));
    run.set_offset(offset);
    run.set_attempt_count(7);
    run.mark_as_unmodified();
    window_with_run_and_appearance_reader(
        run,
        language,
        LiveAppearance::new(Appearance::Dark).reader(),
    )
}

/// Use the actual mounted controls and native TSF edit sessions. A service
/// that retained the old document must never write through the new focus.
#[cfg(windows)]
#[test]
fn tsf_service_cannot_redirect_a_game_edit_to_category() -> Result<(), Box<dyn std::error::Error>> {
    use livesplit_gui::tsf::test_support::Document;

    let fonts = FontContext::new(FontMgr::new());
    let language = LiveLanguage::new(Lang::English);
    let mut editor = saved_editor(&language, TimeSpan::zero());

    let focus = |editor: &mut SplitsEditorWindow, label| -> Result<_, Box<dyn std::error::Error>> {
        let (tree, paths) = editor
            .accessibility_tree("fixture", &fonts, 1000.0, 700.0)?
            .into_parts();
        let id = tree
            .nodes
            .iter()
            .find(|(_, node)| {
                node.label() == Some(resolve(label, language.get()))
                    && matches!(node.role(), Role::EditableComboBox | Role::TextInput)
            })
            .ok_or("missing metadata input")?
            .0;
        editor.handle_accessibility_action(
            &paths[&id],
            &ActionRequest {
                action: Action::Focus,
                data: None,
                target_tree: TreeId::ROOT,
                target_node: id,
            },
        );
        WindowPresentation::editing(editor)
            .ok_or("focused metadata field has no editing context".into())
    };

    let game_context = focus(&mut editor, Label::Game)?;
    let game = Document::attach(&game_context)?;
    game.write(|e| e.replace(0..0, "森"))?;
    let category = Document::attach(&focus(&mut editor, Label::Category)?)?;
    assert!(!game_context.target.is_live());
    assert!(game.write(|e| e.replace(0..0, "stale")).is_err());
    category.write(|e| e.replace(0..0, "山"))?;
    assert_eq!(editor.metadata.game_name.text(), "森");
    assert_eq!(editor.metadata.category_name.text(), "山");

    let attempts = focus(&mut editor, Label::Attempts)?;
    assert_eq!(
        Document::attach(&attempts)?.read(|e| e.input_scope())?,
        livesplit_gui::tsf::test_support::IS_NUMBER
    );
    assert!(category.write(|e| e.replace(0..0, "stale")).is_err());
    Ok(())
}

#[test]
fn invalid_drafts_publish_a_stable_localized_error_until_corrected() {
    let fonts = FontContext::new(FontMgr::new());
    let mut language = LiveLanguage::new(Lang::English);
    let mut editor = saved_editor(&language, TimeSpan::zero());
    let tree = |editor: &mut SplitsEditorWindow| {
        editor
            .accessibility_tree("fixture", &fonts, 1000.0, 700.0)
            .unwrap()
            .into_parts()
    };

    for (caption, reason, bad, good) in [
        (Label::StartTimerAt, Label::InvalidTimerOffset, "?", "-0:05"),
        (
            Label::Attempts,
            Label::InvalidAttemptCount,
            "4294967296",
            "0",
        ),
        (Label::SplitTime, Label::InvalidSegmentTime, "-1", ""),
    ] {
        let (initial, paths) = tree(&mut editor);
        let id = initial
            .nodes
            .iter()
            .find(|(_, node)| {
                node.role() == Role::TextInput
                    && node.label() == Some(resolve(caption, language.get()))
            })
            .unwrap()
            .0;
        let action = |editor: &mut SplitsEditorWindow, action, data| {
            editor.handle_accessibility_action(
                &paths[&id],
                &ActionRequest {
                    action,
                    data,
                    target_tree: TreeId::ROOT,
                    target_node: id,
                },
            )
        };
        action(&mut editor, Action::Focus, None);
        let set = |editor: &mut SplitsEditorWindow, text: &str| {
            action(
                editor,
                Action::SetValue,
                Some(ActionData::Value(text.into())),
            );
        };
        set(&mut editor, bad);
        let mut previous_error = None;

        // Changing UI language remounts the field around the same draft.
        // Further invalid edits must retain the live node and keyboard focus.
        for &lang in SUPPORTED_LANGUAGES {
            language.set(lang);
            editor.theme_changed();
            set(&mut editor, "??");
            let (update, _) = tree(&mut editor);
            assert_eq!(update.focus, id);
            let field = &update.nodes.iter().find(|(key, _)| *key == id).unwrap().1;
            let message = resolve(reason, lang);
            assert_eq!(field.invalid(), Some(Invalid::True));
            assert_eq!(field.description(), Some(message));
            assert_eq!(field.value(), Some("??"));
            let error = field.error_message().unwrap();
            if let Some(previous) = previous_error.replace(error) {
                assert_eq!(previous, error);
            }
            let status = &update
                .nodes
                .iter()
                .find(|(key, _)| *key == error)
                .unwrap()
                .1;
            assert_eq!(status.role(), Role::Status);
            assert_eq!(status.label(), Some(message));
            assert_eq!(status.live(), Some(Live::Polite));
        }
        set(&mut editor, good);
        let (update, _) = tree(&mut editor);
        let field = &update.nodes.iter().find(|(key, _)| *key == id).unwrap().1;
        assert_eq!(field.invalid(), None);
        assert_eq!(field.error_message(), None);
        assert_eq!(field.description(), None);
        assert!(
            update
                .nodes
                .iter()
                .all(|(id, _)| Some(*id) != previous_error)
        );

        set(&mut editor, bad);
        action(&mut editor, Action::Blur, None);
        let (update, _) = tree(&mut editor);
        let field = &update.nodes.iter().find(|(key, _)| *key == id).unwrap().1;
        assert_eq!(field.invalid(), None);
        assert_ne!(field.value(), Some(bad));
    }
}

#[test]
fn equivalent_metadata_spellings_leave_saved_splits_clean() {
    let offset = TimeSpan::from_seconds(12.5);
    for edit_offset in [false, true] {
        let mut window = saved_editor(&LiveLanguage::new(Lang::English), offset);
        let (field, spelling) = if edit_offset {
            (window.metadata.offset.clone(), "0:12.500")
        } else {
            (window.metadata.attempts.clone(), "007")
        };
        field.with_field_mut(|field| field.input.set_text_and_reset_history(spelling.into()));
        window.apply_non_action_update(Update::none());
        assert!(!window.run().has_been_modified());
        assert!(!window.apply_non_action_update(Update::none()).needs_redraw);

        field.with_field_mut(|field| field.input.set_text_and_reset_history("invalid".into()));
        window.apply_non_action_update(Update::none());
        field.with_field_mut(|field| {
            assert!(field.data.invalid);
            assert!(field.data.on_blur(&mut field.input));
            assert_eq!(field.input.text(), spelling);
        });
        assert_eq!(window.run().offset(), offset);
        assert_eq!(window.run().attempt_count(), 7);
    }
}

#[test]
fn pasted_attempt_counts_accept_surrounding_whitespace_and_keep_the_draft() {
    let mut window = saved_editor(&LiveLanguage::new(Lang::English), TimeSpan::zero());
    let attempts = window.metadata.attempts.clone();

    for (text, invalid) in [(" 008 ", false), ("8 9", true)] {
        attempts.with_field_mut(|field| field.input.replace_text(text));
        window.apply_non_action_update(Update::none());
        assert_eq!(window.run().attempt_count(), 8);
        attempts.with_field_mut(|field| {
            assert_eq!(field.data.invalid, invalid);
            assert_eq!(field.input.text(), text);
        });
    }
}

#[test]
fn changing_the_editor_language_preserves_the_exact_saved_offset() {
    let mut language = LiveLanguage::new(Lang::English);
    let offset = TimeSpan::from_seconds(12.345678);
    let mut window = saved_editor(&language, offset);
    language.set(Lang::German);
    window.theme_changed();
    window.apply_non_action_update(Update::none());
    assert_eq!(window.run().offset(), offset);
    assert!(
        !window
            .metadata
            .offset
            .with_field_mut(|field| field.data.invalid)
    );
    assert!(!window.run().has_been_modified());

    window.metadata.offset.with_field_mut(|field| {
        field.input.set_text_and_reset_history(" 1,2345 ".into());
    });
    window.apply_non_action_update(Update::none());
    assert_eq!(
        window.run().offset(),
        TimeSpan::parse("1,2345", Lang::German).unwrap()
    );
    assert!(window.run().has_been_modified());
    assert!(!window.apply_non_action_update(Update::none()).needs_redraw);
}
