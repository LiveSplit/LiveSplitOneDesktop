//! Variable model captures and reconstructed tab frames from independent owners.
//!
//! The parent supplies real CPU editors and shared paint fixtures. These cases
//! never open windows, publish process preferences or run auto-splitter workflows;
//! value drafts and history must remain independent of appearance publication.

use crate::{
    localization::LiveLanguage,
    windows::{
        EditorControls,
        splits_editor_window::{
            SplitsEditorWindow,
            action::SplitsEditorTab,
            controller::tests::{
                input_style::assert_text_input_style,
                shell_appearance_tests::{PIXEL_BYTES, WIDTH, paint, tree},
                window_with_appearance_reader, window_with_run_and_appearance_reader,
            },
            speedrun_com::Fields,
            style::variable_value_input_style,
            variables::VariablesTable,
        },
    },
};
use livesplit_core::{Lang, Run, Segment};
use livesplit_gui::{
    FontContext, WindowPresentation,
    accesskit::{Role, TreeUpdate},
    graphics::text::FontMgr,
    theme::{Appearance, AppearanceHandle, LiveAppearance},
    widgets::{Slot, TextInputChrome},
};

const NAME: &str = "  authored.変数 <tag>  ";
const ORIGINAL: &str = "original.value";
const DRAFT: &str = "  draft.value 診断  ";

#[track_caller]
fn variable_window(language: &LiveLanguage, appearance: AppearanceHandle) -> SplitsEditorWindow {
    let mut run = Run::new();
    run.push_segment(Segment::new("fixture.segment"));
    run.metadata_mut()
        .custom_variable_mut(NAME)
        .permanent()
        .set_value(ORIGINAL);
    window_with_run_and_appearance_reader(run, language, appearance)
}

#[track_caller]
fn assert_models(editor: &SplitsEditorWindow, appearance: Appearance) {
    let expected = variable_value_input_style(appearance);

    for row in &editor.variables.variable_rows {
        let actual = row
            .value
            .with_field_mut(|field| field.data.style(&field.input));
        assert_text_input_style(&actual, &expected);
    }
}

#[test]
fn variable_models_capture_on_creation_and_replacement_while_refresh_retains_drafts_and_history() {
    let language = LiveLanguage::new(Lang::Japanese);
    let mut owner = LiveAppearance::new(Appearance::Dark);
    let mut other = LiveAppearance::new(Appearance::Light);
    let mut editor = variable_window(&language, owner.reader());
    let mut independent = variable_window(&language, other.reader());
    assert_models(&editor, Appearance::Dark);
    assert_models(&independent, Appearance::Light);
    let retained = editor.variables.variable_rows[0].value.clone();
    retained.with_field_mut(|field| {
        field.input.select_all();
        field.input.insert_text(DRAFT);
    });
    owner.set(Appearance::Light);
    editor.shell.active_tab = SplitsEditorTab::Variables;
    editor.theme_changed();
    assert_models(&editor, Appearance::Light);
    assert_eq!(editor.variables.variable_rows[0].name.as_ref(), NAME);
    editor.variables.variable_rows[0]
        .value
        .with_field_mut(|field| {
            assert_eq!(field.input.text(), DRAFT);
            // The model's undo history belongs to the portable editing engine; macOS
            // edits text natively (`livesplit_gui::text_input::NATIVE_EDITING`).
            #[cfg(not(target_os = "macos"))]
            {
                assert!(field.input.undo());
                assert_eq!(field.input.text(), ORIGINAL);
                assert!(field.input.redo());
                assert_eq!(field.input.text(), DRAFT);
            }
        });
    assert_eq!(retained.text(), DRAFT);

    // A value-only editor update takes the existing reuse branch: both handles
    // still address one model, with the palette from the last appearance refresh.
    editor.editor.set_custom_variable(NAME, "core.updated");
    let state = editor.editor_state();
    editor
        .variables
        .sync_variable_inputs_from_editor(&state, editor.appearance.get());
    assert_eq!(retained.text(), "core.updated");
    assert_models(&editor, Appearance::Light);

    // Replacing a name with the same row count exercises the name/order guard;
    // subsequently adding a row changes the length of the name sequence.
    editor.editor.remove_custom_variable(NAME);
    editor.editor.add_custom_variable("renamed.variable");
    let state = editor.editor_state();
    editor
        .variables
        .sync_variable_inputs_from_editor(&state, editor.appearance.get());
    assert_eq!(editor.variables.variable_rows.len(), 1);
    assert_eq!(
        editor.variables.variable_rows[0].name.as_ref(),
        "renamed.variable"
    );
    assert_models(&editor, Appearance::Light);
    editor.editor.add_custom_variable("second.variable");
    let state = editor.editor_state();
    editor
        .variables
        .sync_variable_inputs_from_editor(&state, editor.appearance.get());
    assert_eq!(editor.variables.variable_rows.len(), 2);
    assert_models(&editor, Appearance::Light);
    assert_eq!(retained.text(), "core.updated");

    assert_eq!(
        independent.variables.variable_rows[0].value.text(),
        ORIGINAL
    );

    other.set(Appearance::Dark);
    independent.theme_changed();
    assert_models(&independent, Appearance::Dark);
    drop(owner);
    editor.editor.add_custom_variable("retained.owner");
    let state = editor.editor_state();
    editor
        .variables
        .sync_variable_inputs_from_editor(&state, editor.appearance.get());
    assert_eq!(editor.variables.variable_rows.len(), 3);
    assert_models(&editor, Appearance::Light);
}

#[track_caller]
fn assert_variables_outer_insets(tree: &TreeUpdate, populated: bool) {
    let bounds = |role| {
        tree.nodes
            .iter()
            .find(|(_, node)| node.role() == role)
            .and_then(|(_, node)| node.bounds())
            .unwrap()
    };
    let label = bounds(Role::Paragraph);
    // In a populated custom row the remove button is the outermost control.
    // In an empty panel the message itself spans the available width.
    let right = if populated {
        bounds(Role::Button).x1
    } else {
        label.x1
    };
    let inset = 1.0 + 18.0; // The panel frame plus the cell's outer padding.
    assert_eq!([label.x0, f64::from(WIDTH) - right], [inset; 2]);
}

#[track_caller]
fn assert_frame(pixels: &[u8], appearance: Appearance, tab: SplitsEditorTab, populated: bool) {
    // A populated Variables tab paints right up to the frame. The other
    // panels and the empty-state message leave the frame background visible.
    let samples = if tab == SplitsEditorTab::Variables {
        let fill = if populated {
            appearance.light_row_color()
        } else {
            appearance.dark_row_color()
        };
        // Sample the last pixel inside the frame and the old divider location.
        // Both are clear of the thumb even on a long list.
        [
            (WIDTH as usize - 2, 4, fill),
            (WIDTH as usize - 17, 4, fill),
        ]
    } else {
        [
            (6, 6, appearance.dark_row_color()),
            (24, 6, appearance.dark_row_color()),
        ]
    };
    for (x, y, color) in samples {
        let offset = (y * WIDTH as usize + x) * PIXEL_BYTES;

        assert_eq!(
            &pixels[offset..offset + PIXEL_BYTES],
            &[color.r(), color.g(), color.b(), color.a()]
        );
    }
}

#[test]
fn both_editor_tab_frames_capture_owner_on_rebuild_without_changing_content_geometry() {
    let fonts = FontContext::new(FontMgr::new());
    let language = LiveLanguage::new(Lang::Japanese);

    // Thirty rows exceed the fixture viewport and exercise the scrollbar lane.
    for (tab, row_count) in [
        (SplitsEditorTab::Variables, 0),
        (SplitsEditorTab::Variables, 1),
        (SplitsEditorTab::Variables, 30),
        (SplitsEditorTab::AutoSplitter, 0),
    ] {
        let mut owner = LiveAppearance::new(Appearance::Dark);
        let mut other = LiveAppearance::new(Appearance::Light);
        let mut editor = if row_count > 0 {
            variable_window(&language, owner.reader())
        } else {
            window_with_appearance_reader(&language, owner.reader())
        };

        for index in 1..row_count {
            editor
                .editor
                .add_custom_variable(format!("fixture.variable.{index}"));
        }

        editor.shell.active_tab = tab;
        editor.rebuild_root();
        editor.theme_changed();
        let mut view = Slot::new(editor.shell.editor_panel.clone());
        let dark = paint(&mut view, &fonts);
        assert_frame(&dark, Appearance::Dark, tab, row_count > 0);
        let initial = tree(&view).into_parts();
        if tab == SplitsEditorTab::Variables {
            assert_variables_outer_insets(&initial.0, row_count > 0);
        }

        let geometry = |tree: &TreeUpdate| {
            tree.nodes
                .iter()
                .map(|(id, node)| {
                    (
                        *id,
                        node.role(),
                        node.label().map(str::to_owned),
                        node.bounds(),
                    )
                })
                .collect::<Vec<_>>()
        };

        let (_, mut independent) = VariablesTable::mount(
            &[],
            &Fields::default(),
            &language.reader(),
            &other.reader(),
            &EditorControls::for_tests(),
        );

        let independent_pixels = paint(&mut independent, &fonts);
        assert_frame(
            &independent_pixels,
            Appearance::Light,
            SplitsEditorTab::Variables,
            false,
        );
        owner.set(Appearance::Light);
        // Only populated variables have live remove-icon paint. Their captured
        // frame is checked independently of that deliberately live content.
        let published = paint(&mut view, &fonts);
        assert_frame(&published, Appearance::Dark, tab, row_count > 0);

        if row_count == 0 {
            assert!(published == dark);
        } else {
            assert!(published != dark);
            let inputs: Vec<_> = initial
                .0
                .nodes
                .iter()
                .filter(|(_, node)| node.role() == Role::TextInput)
                .filter_map(|(_, node)| node.bounds())
                .collect();

            // The row places its 24-pixel remove icon eight pixels
            // after the flexible input. Publication may change only those icons;
            // captured table, text and input paint must remain byte-identical.
            for (index, (before, after)) in dark
                .as_chunks::<PIXEL_BYTES>()
                .0
                .iter()
                .zip(published.as_chunks::<PIXEL_BYTES>().0)
                .enumerate()
            {
                if before != after {
                    let x = (index % WIDTH as usize) as f64;
                    let y = (index / WIDTH as usize) as f64;

                    assert!(
                        inputs.iter().any(|bounds| x >= bounds.x1 + 8.0
                            && x < bounds.x1 + 32.0
                            && y >= bounds.y0
                            && y < bounds.y1),
                        "only live remove-icon pixels change at ({x}, {y})"
                    );
                }
            }
        }

        assert!(paint(&mut independent, &fonts) == independent_pixels);
        editor.theme_changed();
        let light = paint(&mut view, &fonts);
        assert_frame(&light, Appearance::Light, tab, row_count > 0);
        assert!(light != dark);
        assert_eq!(geometry(&tree(&view).into_parts().0), geometry(&initial.0));
        assert_models(&editor, Appearance::Light);
        owner.set(Appearance::Dark);
        editor.theme_changed();
        assert!(paint(&mut view, &fonts) == dark);
        drop(owner);
        other.set(Appearance::Dark);
        editor.theme_changed();
        assert!(paint(&mut view, &fonts) == dark);
    }
}
