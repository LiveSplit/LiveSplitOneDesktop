//! Editor refresh regressions through real retained inputs and accessibility.
//!
//! Local publishers and CPU layout replace no native windows or host settings.
//! A chrome refresh must not initialize another controller, commit a draft, or
//! cancel selection/composition; logical cell identities stay with their models.

use crate::{
    localization::LiveLanguage,
    ui::{
        auto_splitter_form::{AutoSplitterSettingBinding, auto_splitter_compact_text_input_handle},
        windows::editors::splits::{
            SplitsEditorWindow,
            controller::tests::{
                appearance::{paint, tree},
                window_with_appearance_reader,
            },
            segments::SegmentCommand,
            shell::action::SplitsEditorCommand,
            variables::variable_row_input_handles_from_values,
        },
    },
};
use livesplit_core::Lang;
use livesplit_gui::{
    FontContext, WindowPresentation,
    accesskit::{Action, ActionRequest, Role, TreeId},
    graphics::text::FontMgr,
    text_input::TextInput as Input,
    theme::{Appearance, CaretWidth, Contrast, LiveAppearance, Motion},
    widgets::{TextInputChrome, TextInputHandle, Widget},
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
        for compose in [
            false,
            // Compositions reach the model only with the portable editing engine;
            // macOS composes in the native view (`livesplit_gui::text_input::NATIVE_EDITING`).
            #[cfg(not(target_os = "macos"))]
            true,
        ] {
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
                    node.role()
                        == (if matches!(target, Field::Game) {
                            Role::EditableComboBox
                        } else {
                            Role::TextInput
                        })
                        && node.value() == Some("fixture.unique")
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

                #[cfg(not(target_os = "macos"))]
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
                Appearance::Dark,
            ] {
                language.set(Lang::Japanese);
                appearance.set(next);
                editor.theme_changed();
                paint(&mut editor.shell.root, &fonts);
                assert_eq!(tree(&editor.shell.root).into_parts().0.focus, id);
                assert!(editor.ime_allowed());

                let width = match target {
                    Field::Game => editor
                        .metadata
                        .game_name
                        .with_field_mut(|field| field.data.style.caret_width),
                    Field::Name => editor.segments.segment_rows[1]
                        .name
                        .with_field_mut(|field| field.data.style.caret_width),
                    Field::Time => editor.segments.segment_rows[1]
                        .segment_time
                        .with_field_mut(|field| field.data.style.caret_width),
                    Field::Group => editor.segments.group_names[0]
                        .with_field_mut(|field| field.data.style.caret_width),
                };

                assert_eq!(width, next.caret_width().logical_pixels());
                with_input(&mut editor, target, |input| {
                    assert_eq!(input.text(), "é中 draft");
                    assert_eq!(input.selected_text().as_deref(), Some("é中"));
                    assert_eq!(input.has_active_preedit(), compose);
                });
            }

            // The model's undo history belongs to the portable editing engine; macOS
            // edits text natively (`livesplit_gui::text_input::NATIVE_EDITING`).
            #[cfg(not(target_os = "macos"))]
            with_input(&mut editor, target, |input| {
                input.clear_preedit();
                assert!(input.undo());
                assert_eq!(input.text(), "fixture.unique");
            });
        }
    }
}

#[track_caller]
fn assert_width<T: TextInputChrome>(handle: &TextInputHandle<T>, width: CaretWidth) {
    handle.with_field_mut(|field| {
        assert_eq!(
            field.data.style(&field.input).caret_width,
            width.logical_pixels()
        );
    });
}

#[test]
fn system_width_updates_fields_on_inactive_editor_tabs() {
    let language = LiveLanguage::new(Lang::English);
    let mut appearance = LiveAppearance::new(Appearance::Dark);
    let mut editor = window_with_appearance_reader(&language, appearance.reader());
    editor
        .variables
        .variable_rows
        .push(variable_row_input_handles_from_values(
            "fixture.variable",
            "value",
            Appearance::Dark,
        ));
    let text = auto_splitter_compact_text_input_handle("", "text".into(), Appearance::Dark);
    let file = auto_splitter_compact_text_input_handle("", "file".into(), Appearance::Dark);
    editor.auto_splitter.auto_splitter_settings.bindings = vec![
        AutoSplitterSettingBinding::TextInput {
            key: "text".into(),
            description: "text".into(),
            tooltip: None,
            default_value: String::new(),
            handle: text.clone(),
        },
        AutoSplitterSettingBinding::FileSelect {
            key: "file".into(),
            description: "file".into(),
            tooltip: None,
            filters: Vec::new(),
            handle: file.clone(),
        },
    ];

    for width in [CaretWidth::new(8).unwrap(), CaretWidth::DEFAULT] {
        appearance.set(Appearance::Dark.with_caret_width(width));
        editor.refresh_input_styles();
        assert_width(&editor.metadata.game_name, width);
        assert_width(&editor.metadata.category_name, width);
        assert_width(&editor.metadata.offset, width);
        assert_width(&editor.metadata.attempts, width);

        for row in &editor.segments.segment_rows {
            for handle in [
                &row.name,
                &row.split_time,
                &row.segment_time,
                &row.best_segment_time,
            ]
            .into_iter()
            .chain(&row.comparison_times)
            {
                assert_width(handle, width);
            }
        }

        assert_width(&editor.variables.variable_rows[0].value, width);
        assert_width(&editor.auto_splitter.auto_splitter_path, width);
        assert_width(&text, width);
        assert_width(&file, width);
    }
}
