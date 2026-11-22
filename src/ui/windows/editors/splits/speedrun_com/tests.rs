//! Windowless metadata-dropdown choices, imported values and accessibility.

use crate::{
    integrations::speedrun_com::tests::info,
    localization::SUPPORTED_LANGUAGES,
    ui::windows::editors::splits::{shell::style::variables_table_style, speedrun_com::*},
};
use livesplit_core::{Run, Segment};
use livesplit_gui::{
    AccessibilityBuilder, FontContext, PopupCommandQueue,
    accesskit::Role,
    graphics::{Rect, text::FontMgr},
    widgets::Widget,
};

#[track_caller]
fn editor() -> RunEditor {
    let mut run = Run::new();
    run.push_segment(Segment::new("Segment"));
    RunEditor::new(run).unwrap()
}

#[test]
fn unchanged_metadata_choices_update_handles_without_replacing_widgets() {
    let info = info();
    let editor = editor();
    let mut fields = Fields::default();

    let sync = |fields: &mut Fields, category| {
        fields.sync(
            Some(&info),
            category,
            editor.run().metadata(),
            Lang::English,
        )
    };

    assert!(sync(&mut fields, "Any%"));
    assert!(!sync(&mut fields, "Any%"));
    assert!(sync(&mut fields, "100%"));
    assert!(!sync(&mut fields, "100%"));
}

#[test]
fn metadata_dropdowns_store_site_labels_and_allow_clearing() {
    let info = info();

    for &lang in SUPPORTED_LANGUAGES {
        let mut editor = editor();
        let mut fields = Fields::default();

        fields.sync(Some(&info), "Any%", editor.run().metadata(), lang);

        assert_eq!(fields.rows.len(), 4);

        for field in &fields.rows {
            field.handle.set_selected(Some(1));
        }

        fields.emulator.as_ref().unwrap().set(true);
        assert!(fields.apply(&mut editor));
        assert!(!fields.apply(&mut editor));
        assert_eq!(editor.run().metadata().region_name(), "Region");
        assert_eq!(editor.run().metadata().platform_name(), "Console");

        assert_eq!(
            editor
                .run()
                .metadata()
                .speedrun_com_variables
                .get("Global")
                .unwrap(),
            "Easy"
        );

        assert_eq!(
            editor
                .run()
                .metadata()
                .speedrun_com_variables
                .get("Category Variable")
                .unwrap(),
            "First"
        );

        assert!(editor.run().metadata().uses_emulator());

        for field in &fields.rows {
            field.handle.set_selected(Some(0));
        }

        assert!(fields.apply(&mut editor));
        assert!(editor.run().metadata().region_name().is_empty());
        assert!(editor.run().metadata().platform_name().is_empty());
        assert_eq!(editor.run().metadata().speedrun_com_variables().count(), 0);
    }
}

#[test]
fn category_projection_excludes_level_variables_and_keeps_pending_global_selection() {
    let info = info();
    let mut fields = Fields::default();
    let editor = editor();

    fields.sync(Some(&info), "Any%", editor.run().metadata(), Lang::English);

    let global = fields
        .rows
        .iter()
        .find(|field| field.key == Key::Variable("Global".into()))
        .unwrap()
        .handle
        .clone();
    global.set_selected(Some(1));

    fields.sync(Some(&info), "100%", editor.run().metadata(), Lang::German);

    assert_eq!(fields.rows.len(), 3);
    assert_eq!(global.selected_text().as_deref(), Some("Easy"));
    global.set_selected(Some(2));
    let retained = fields
        .rows
        .iter()
        .find(|field| field.key == Key::Variable("Global".into()))
        .unwrap();
    assert_eq!(retained.handle.selected_text().as_deref(), Some("Hard"));

    fields.sync(None, "Any%", editor.run().metadata(), Lang::English);

    assert!(fields.rows.is_empty() && fields.emulator.is_none());
}

#[test]
fn imported_unknown_values_remain_until_the_runner_selects_a_site_choice() {
    let info = info();
    let mut editor = editor();
    editor.set_speedrun_com_variable("Global", "Legacy 値");
    let mut fields = Fields::default();

    fields.sync(Some(&info), "Any%", editor.run().metadata(), Lang::English);

    let global = fields
        .rows
        .iter()
        .find(|field| field.key == Key::Variable("Global".into()))
        .unwrap()
        .handle
        .clone();
    assert_eq!(global.selected_text().as_deref(), Some("Legacy 値"));
    assert!(!fields.apply(&mut editor));

    assert_eq!(
        editor
            .run()
            .metadata()
            .speedrun_com_variables
            .get("Global")
            .unwrap(),
        "Legacy 値"
    );

    global.set_selected(Some(1));
    assert!(fields.apply(&mut editor));

    fields.sync(Some(&info), "Any%", editor.run().metadata(), Lang::English);

    assert!(!global.items().iter().any(|value| value == "Legacy 値"));

    assert_eq!(
        editor
            .run()
            .metadata()
            .speedrun_com_variables
            .get("Global")
            .unwrap(),
        "Easy"
    );
}

#[test]
fn site_fields_are_named_select_only_controls_without_internal_textbox_labels() {
    let fonts = FontContext::new(FontMgr::new());
    let info = info();
    let editor = editor();

    for &lang in SUPPORTED_LANGUAGES {
        let mut fields = Fields::default();

        fields.sync(Some(&info), "Any%", editor.run().metadata(), lang);

        let commands = PopupCommandQueue::new();
        let mut content = fields.append_rows(
            Table::with_style(variables_table_style(Appearance::Dark)),
            lang,
            Appearance::Dark,
            &commands.producer(),
        );
        let bounds = Rect::from_wh(700.0, 700.0);
        content.layout(&fonts, bounds).unwrap();
        let mut builder = AccessibilityBuilder::new("fixture", bounds);
        let mut nodes = Vec::new();
        content.append_accessibility(&mut builder, &mut Vec::new(), &mut nodes);
        let (tree, _) = builder.finish(nodes).into_parts();

        assert_eq!(
            tree.nodes
                .iter()
                .filter(|(_, node)| node.role() == Role::ComboBox)
                .count(),
            4
        );

        assert!(
            !tree
                .nodes
                .iter()
                .any(|(_, node)| node.role() == Role::TextInput)
        );

        for field in &fields.rows {
            assert!(
                tree.nodes
                    .iter()
                    .any(|(_, node)| node.role() == Role::ComboBox
                        && node.label() == Some(field.label.as_str()))
            );
        }
    }
}

#[test]
fn emulator_switch_is_centered_in_the_value_column_and_on_its_label() {
    let fonts = FontContext::new(FontMgr::new());
    let info = info();
    let editor = editor();
    let bounds = Rect::from_wh(700.0, 700.0);

    for &lang in SUPPORTED_LANGUAGES {
        let mut fields = Fields::default();

        fields.sync(Some(&info), "Any%", editor.run().metadata(), lang);

        let commands = PopupCommandQueue::new();
        let mut content = fields.append_rows(
            Table::with_style(variables_table_style(Appearance::Dark)),
            lang,
            Appearance::Dark,
            &commands.producer(),
        );
        content.layout(&fonts, bounds).unwrap();

        let mut builder = AccessibilityBuilder::new("fixture", bounds);
        let mut nodes = Vec::new();
        content.append_accessibility(&mut builder, &mut Vec::new(), &mut nodes);
        let (tree, _) = builder.finish(nodes).into_parts();
        let name = resolve(Label::UsesEmulator, lang);
        let label = tree
            .nodes
            .iter()
            .find(|(_, node)| node.role() == Role::Paragraph && node.label() == Some(name))
            .unwrap()
            .1
            .bounds()
            .unwrap();
        let toggle = tree
            .nodes
            .iter()
            .find(|(_, node)| node.role() == Role::Switch && node.label() == Some(name))
            .unwrap()
            .1
            .bounds()
            .unwrap();

        let column = tree
            .nodes
            .iter()
            .find(|(_, node)| node.role() == Role::ComboBox)
            .unwrap()
            .1
            .bounds()
            .unwrap();
        assert_eq!(
            toggle.width(),
            f64::from(Appearance::Dark.toggle_style().track_width)
        );
        assert_eq!(toggle.x0 + toggle.x1, column.x0 + column.x1);
        assert!(((label.y0 + label.y1) - (toggle.y0 + toggle.y1)).abs() < 1.0);
    }
}
