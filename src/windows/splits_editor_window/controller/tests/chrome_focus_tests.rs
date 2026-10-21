//! Editor refresh regressions through real retained inputs and accessibility.
//!
//! Local publishers and CPU layout replace no native windows or host settings.
//! A chrome refresh must not initialize another controller, commit a draft, or
//! cancel selection/composition; logical cell identities stay with their models.

use crate::{
    localization::LiveLanguage,
    windows::splits_editor_window::{
        SplitsEditorWindow,
        action::SplitsEditorCommand,
        controller::tests::{
            shell_appearance_tests::{paint, tree},
            window_with_appearance_reader,
        },
        segments::SegmentCommand,
    },
};
use livesplit_core::Lang;
use livesplit_gui::{
    FontContext, WindowPresentation,
    accesskit::{Action, ActionRequest, Role, TreeId},
    skia_safe::FontMgr,
    text_input::TextInput as Input,
    theme::{Appearance, CaretWidth, Contrast, LiveAppearance, Motion},
    widgets::Widget,
};

#[derive(Clone, Copy)]
enum Field {
    Game,
    Name,
    Time,
    Group,
}

#[track_caller]
fn with_input<R>(
    editor: &mut SplitsEditorWindow,
    target: Field,
    apply: impl FnOnce(&mut Input) -> R,
) -> R {
    match target {
        Field::Game => editor
            .metadata
            .game_name
            .with_field_mut(|field| apply(&mut field.input)),
        Field::Name => editor.segments.segment_rows[1]
            .name
            .with_field_mut(|field| apply(&mut field.input)),
        Field::Time => editor.segments.segment_rows[1]
            .segment_time
            .with_field_mut(|field| apply(&mut field.input)),
        Field::Group => {
            editor.segments.group_names[0].with_field_mut(|field| apply(&mut field.input))
        }
    }
}

#[test]
fn chrome_refresh_preserves_focused_metadata_segment_and_group_editing() {
    let fonts = FontContext::new(FontMgr::new());

    for target in [Field::Game, Field::Name, Field::Time, Field::Group] {
        for compose in [false, true] {
            let mut language = LiveLanguage::new(Lang::English);
            let mut appearance = LiveAppearance::new(Appearance::Dark);
            let mut editor = window_with_appearance_reader(&language, appearance.reader());
            editor.handle_action(SplitsEditorCommand::Segments(
                SegmentCommand::SelectSegment(1),
            ));
            editor.handle_action(SplitsEditorCommand::Segments(
                SegmentCommand::SelectSegmentRange(2),
            ));
            editor.handle_action(SplitsEditorCommand::Segments(SegmentCommand::CreateGroup));
            with_input(&mut editor, target, |input| {
                input.set_text_and_reset_history("fixture.unique".into())
            });
            paint(&mut editor.shell.root, &fonts);
            let (before, paths) = tree(&editor.shell.root).into_parts();
            let id = before
                .nodes
                .iter()
                .find(|(_, node)| {
                    node.role() == Role::TextInput && node.value() == Some("fixture.unique")
                })
                .unwrap()
                .0;
            editor.shell.root.handle_accessibility_action(
                &paths[&id],
                &ActionRequest {
                    action: Action::Focus,
                    target_tree: TreeId::ROOT,
                    target_node: id,
                    data: None,
                },
            );
            with_input(&mut editor, target, |input| {
                input.select_all();
                input.insert_text("é中 draft");
                input.set_selection(0, "é中".len());

                if compose {
                    input.set_preedit("한".into(), Some((0, 0)));
                }
            });

            for next in [
                Appearance::Light,
                Appearance::Dark
                    .with_motion(Motion::Reduced)
                    .with_contrast(Contrast::Increased)
                    .with_caret_width(CaretWidth::new(8).unwrap()),
            ] {
                language.set(Lang::Japanese);
                appearance.set(next);
                editor.theme_changed();
                paint(&mut editor.shell.root, &fonts);
                assert_eq!(tree(&editor.shell.root).into_parts().0.focus, id);
                assert!(editor.ime_allowed());
                with_input(&mut editor, target, |input| {
                    assert_eq!(input.text(), "é中 draft");
                    assert_eq!(input.selected_text().as_deref(), Some("é中"));
                    assert_eq!(input.has_active_preedit(), compose);
                });
            }

            with_input(&mut editor, target, |input| {
                input.clear_preedit();
                assert!(input.undo());
                assert_eq!(input.text(), "fixture.unique");
            });
        }
    }
}
