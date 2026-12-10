//! Explicit-language filter, text-model and nested-panel presentation fixtures.
//!
//! These use CPU fonts and test-owned bindings, without runtime modules, chooser
//! windows, persistence or global preference changes. The upstream Widget type is
//! not externally constructible; bindings expose the actual text/panel seams here.

use crate::{
    localization::{Label, LiveLanguage, SUPPORTED_LANGUAGES, resolve},
    ui::{
        auto_splitter_form::{
            AutoSplitterSettingBinding, AutoSplitterSettingsEditor,
            auto_splitter_compact_text_input_handle, auto_splitter_setting_text_input_handle,
            build_auto_splitter_settings_panel_content,
            file_dialogs::auto_splitter_filter_extensions,
        },
        editor_controls::EditorControls,
    },
};
use livesplit_core::{
    Lang,
    auto_splitting::settings::{FileFilter, Value},
};
use livesplit_gui::{
    AccessibilityBuilder, FontContext,
    accesskit::{Action, Node, NodeId, Role, TreeUpdate},
    graphics::{Rect, text::FontMgr},
    text_input::TextInputCaption,
    theme::Appearance,
    widgets::{CollapsibleHandle, DropdownHandle, TextInputChrome, ToggleHandle, Widget},
};

#[test]
fn filter_projection_uses_supplied_language_and_preserves_authored_and_technical_content() {
    let generated = FileFilter::Name {
        description: None,
        pattern: "*.abcxyz *.defxyz".into(),
    };

    let png = FileFilter::Name {
        description: None,
        pattern: "*.png".into(),
    };

    let image = FileFilter::MimeType("image/*".into());
    let json = FileFilter::MimeType("application/json".into());
    let image_extensions = auto_splitter_filter_extensions(&image, Lang::English)
        .expect("image MIME filters have known extensions")
        .1;
    let json_extensions = auto_splitter_filter_extensions(&json, Lang::English)
        .expect("JSON MIME filters have known extensions")
        .1;

    for &lang in SUPPORTED_LANGUAGES {
        let (label, extensions) = auto_splitter_filter_extensions(&generated, lang)
            .expect("the supplied patterns contain usable extensions");

        assert_eq!(
            label,
            resolve(Label::FileTypePattern, lang).replace("{type}", "ABCXYZ, DEFXYZ")
        );

        assert_eq!(extensions, ["abcxyz", "defxyz"]);

        assert_eq!(
            auto_splitter_filter_extensions(&png, lang).expect("PNG has a known MIME type"),
            (
                format!("{} (image/png)", resolve(Label::Image, lang)),
                vec!["png".to_owned()]
            )
        );

        assert_eq!(
            auto_splitter_filter_extensions(&image, lang)
                .expect("image MIME filters have known extensions"),
            (
                resolve(Label::Image, lang).to_owned(),
                image_extensions.clone()
            )
        );

        assert_eq!(
            auto_splitter_filter_extensions(&json, lang)
                .expect("JSON MIME filters have known extensions"),
            (
                format!("{} (application/json)", resolve(Label::Files, lang)),
                json_extensions.clone()
            )
        );

        for description in ["", "  module: <tag> 診断\r\n"] {
            let authored = FileFilter::Name {
                description: Some(description.into()),
                pattern: "*.tar.gz *.ABCXYZ".into(),
            };

            assert_eq!(
                auto_splitter_filter_extensions(&authored, lang)
                    .expect("authored filters keep usable extensions"),
                (
                    description.to_owned(),
                    vec!["tar.gz".to_owned(), "ABCXYZ".to_owned()]
                )
            );
        }

        for filter in [
            FileFilter::Name {
                description: None,
                pattern: "*.* README".into(),
            },
            FileFilter::MimeType("*/*".into()),
            FileFilter::MimeType("invalid".into()),
            FileFilter::MimeType("fixture/unknown-type".into()),
        ] {
            assert!(auto_splitter_filter_extensions(&filter, lang).is_none());
        }
    }
}

#[test]
fn file_input_construction_preserves_text_and_uses_the_supplied_placeholder_language() {
    for &lang in SUPPORTED_LANGUAGES {
        let input = auto_splitter_setting_text_input_handle(
            "  fixture.dat  ".into(),
            lang,
            Appearance::Dark,
        );

        input.with_field_mut(|field| {
            assert_eq!(
                field.data.caption(),
                TextInputCaption::Placeholder(resolve(Label::AutoSplitterDefaultPlaceholder, lang))
            );

            assert_eq!(field.input.text(), "  fixture.dat  ");
            field.input.select_all();
            field.input.insert_text("fixture.edited.dat");
            // The model's undo history belongs to the portable editing engine; macOS
            // edits text natively (`livesplit_gui::text_input::NATIVE_EDITING`).
            #[cfg(not(target_os = "macos"))]
            {
                assert!(field.input.undo());
                assert_eq!(field.input.text(), "  fixture.dat  ");
                assert!(field.input.redo());
                assert_eq!(field.input.text(), "fixture.edited.dat");
            }
        });
    }
}

#[track_caller]
fn disclosure_panel<'a>(
    tree: &'a TreeUpdate,
    label: &str,
    level: usize,
) -> (NodeId, NodeId, &'a Node) {
    let (heading_id, heading) = tree
        .nodes
        .iter()
        .find(|(_, node)| node.role() == Role::Heading && node.level() == Some(level))
        .expect("each module title exposes its authored place in heading navigation");
    let [button_id] = heading.children() else {
        panic!("a disclosure heading contains only its button");
    };
    assert_eq!(heading.labelled_by(), &[*button_id]);
    let (_, button) = tree.nodes.iter().find(|(id, _)| id == button_id).unwrap();
    assert_eq!(button.role(), Role::Button);
    assert_eq!(button.label(), Some(label));
    assert_eq!(button.is_expanded(), Some(true));
    assert!(button.supports_action(Action::Focus));
    assert!(button.supports_action(Action::Collapse));
    assert_eq!(button.has_popup(), None);
    assert!(button.supports_action(Action::ShowContextMenu));
    let [panel_id] = button.controls() else {
        panic!("the open disclosure identifies its settings panel");
    };
    let (_, panel) = tree.nodes.iter().find(|(id, _)| id == panel_id).unwrap();
    assert_eq!(panel.role(), Role::Group);
    assert_eq!(panel.labelled_by(), &[*button_id]);
    (*heading_id, *panel_id, panel)
}

#[test]
fn nested_panel_language_preserves_module_content_and_existing_control_state() {
    let fonts = FontContext::new(FontMgr::new());
    let root_heading = CollapsibleHandle::new(true);
    let nested_heading = CollapsibleHandle::new(true);
    let choice = DropdownHandle::new(["module.選択A", "module.β"], None);
    let toggle = ToggleHandle::new(true);

    let file = auto_splitter_setting_text_input_handle(
        "fixture.dat".into(),
        Lang::English,
        Appearance::Dark,
    );

    let text = auto_splitter_compact_text_input_handle(
        "module.placeholder",
        "  module.value  ".into(),
        Appearance::Dark,
    );

    let mut settings: AutoSplitterSettingsEditor<super::FormAction> =
        AutoSplitterSettingsEditor::new(Some("fixture.wasm".into()));
    settings.bindings = vec![
        AutoSplitterSettingBinding::Title {
            key: "root".into(),
            description: "module.root".into(),
            tooltip: None,
            heading_level: 0,
            handle: root_heading.clone(),
        },
        AutoSplitterSettingBinding::Bool {
            key: "bool".into(),
            description: "module.bool".into(),
            tooltip: Some("module.tooltip".into()),
            default_value: false,
            handle: toggle.clone(),
        },
        AutoSplitterSettingBinding::Title {
            key: "nested".into(),
            description: "module.nested".into(),
            tooltip: Some("module.heading.help".into()),
            heading_level: 1,
            handle: nested_heading.clone(),
        },
        AutoSplitterSettingBinding::Choice {
            key: "choice".into(),
            description: "module.choice".into(),
            tooltip: None,
            default_option_key: "missing".into(),
            option_keys: vec!["a".into(), "b".into()],
            handle: choice.clone(),
        },
        AutoSplitterSettingBinding::FileSelect {
            key: "file".into(),
            description: "module.file".into(),
            tooltip: Some("module.file.help".into()),
            filters: vec![],
            handle: file.clone(),
        },
        AutoSplitterSettingBinding::TextInput {
            key: "text".into(),
            description: "module.text".into(),
            tooltip: None,
            default_value: "module.default".into(),
            handle: text.clone(),
        },
    ];
    settings
        .settings_map
        .insert("bool".into(), Value::Bool(true));
    settings
        .settings_map
        .insert("file".into(), Value::String("fixture.dat".into()));
    settings
        .settings_map
        .insert("text".into(), Value::String("  module.value  ".into()));
    settings.reset_enabled.set(true);
    let original_map = settings.settings_map.clone();
    // The complete fixture fits in logical CPU layout bounds. No native surface
    // or popup is needed to inspect the same accessible controls used by the UI.
    let bounds = Rect::from_xywh(0.0, 0.0, 900.0, 1200.0);

    for &lang in SUPPORTED_LANGUAGES {
        let mut panel = build_auto_splitter_settings_panel_content(
            &settings,
            LiveLanguage::new(lang).reader(),
            Appearance::Dark,
            &EditorControls::for_tests(),
            &crate::ui::auto_splitter_form::style::auto_splitter_setting_section_style(
                Appearance::Dark,
            ),
        );

        panel
            .layout(&fonts, bounds)
            .expect("the panel lays out using embedded fonts");
        let mut builder = AccessibilityBuilder::new("fixture", bounds);
        let mut nodes = Vec::new();
        panel.append_accessibility(&mut builder, &mut Vec::new(), &mut nodes);
        let tree = builder.finish(nodes).into_parts().0;
        let choice_node = tree
            .nodes
            .iter()
            .find(|(_, node)| node.role() == Role::ComboBox)
            .expect("the expanded nested section contains the choice control");

        assert_eq!(
            choice_node.1.placeholder(),
            Some(resolve(Label::SelectOption, lang))
        );

        let (_, _, outer) = disclosure_panel(&tree, "module.root", 1);
        let (nested_heading_id, nested_id, nested) = disclosure_panel(&tree, "module.nested", 2);
        let (_, disclosure) = tree
            .nodes
            .iter()
            .find(|(_, n)| n.role() == Role::Button && n.label() == Some("module.nested"))
            .unwrap();
        assert_eq!(disclosure.description(), Some("module.heading.help"));
        assert!(outer.children().contains(&nested_heading_id));
        assert!(outer.children().contains(&nested_id));

        // File text and the adjacent browse action share the field, but the
        // action keeps its own name instead of masquerading as a second input.
        for (name, role, panel, help) in [
            ("module.bool", Role::Switch, outer, Some("module.tooltip")),
            ("module.choice", Role::ComboBox, nested, None),
            (
                "module.file",
                Role::TextInput,
                nested,
                Some("module.file.help"),
            ),
            ("module.text", Role::TextInput, nested, None),
        ] {
            let (caption, _) = tree
                .nodes
                .iter()
                .find(|(_, node)| node.role() == Role::Label && node.value() == Some(name))
                .unwrap();
            let (field, value) = tree
                .nodes
                .iter()
                .find(|(_, node)| node.role() == role && node.labelled_by() == [*caption])
                .unwrap();
            let (group_id, group) = tree
                .nodes
                .iter()
                .find(|(_, node)| node.role() == Role::Group && node.labelled_by() == [*caption])
                .unwrap();
            assert_eq!(value.description(), help);
            assert!(group.children().contains(caption) && group.children().contains(field));
            assert!(panel.children().contains(group_id));
            if name == "module.file" {
                let (_, browse) = tree
                    .nodes
                    .iter()
                    .find(|(id, node)| group.children().contains(id) && node.role() == Role::Button)
                    .unwrap();
                assert!(browse.label().is_some() && browse.labelled_by().is_empty());
                assert_eq!(browse.description(), None);
            }
        }

        assert_eq!(choice.items(), ["module.選択A", "module.β"]);
        assert!(choice.selected_index().is_none());
        assert!(toggle.get());
        assert_eq!(file.text(), "fixture.dat");
        assert_eq!(text.text(), "  module.value  ");
        assert!(root_heading.get() && nested_heading.get());
        assert!(settings.reset_enabled.get());
        assert!(settings.settings_map.is_unchanged(&original_map));
    }

    // A panel rebuild must keep the caller's disclosure state and shared input
    // model. Binding synchronization and runtime writes are separate workflows.
    nested_heading.set(false);

    let mut panel = build_auto_splitter_settings_panel_content(
        &settings,
        LiveLanguage::new(Lang::German).reader(),
        Appearance::Dark,
        &EditorControls::for_tests(),
        &crate::ui::auto_splitter_form::style::auto_splitter_setting_section_style(
            Appearance::Dark,
        ),
    );

    panel
        .layout(&fonts, bounds)
        .expect("the panel lays out using embedded fonts");
    assert!(!nested_heading.get());
    assert!(root_heading.get());
    assert_eq!(file.text(), "fixture.dat");
}
