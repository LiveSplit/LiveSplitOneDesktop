//! Explicit-language catalog content and retained-control fixtures.
//!
//! The parent supplies a CPU editor with no executor. These fixtures adopt no
//! modules, launch no lookup/download tasks and publish no global preferences;
//! refresh must preserve authored content and existing shared control widgets.

use crate::{
    integrations::auto_splitter_catalog::{CatalogEntry, CatalogError},
    localization::{Label, SUPPORTED_LANGUAGES, resolve},
    ui::{
        catalog_errors::catalog_error_text,
        windows::editors::splits::{
            SplitsEditorWindow,
            auto_splitter::{
                AutoSplitterCommand,
                catalog::{CatalogActions, tests::window},
            },
            shell::action::SplitsEditorCommand,
        },
    },
};
use livesplit_core::Lang;
use livesplit_gui::{
    AccessibilityBuilder, FontContext,
    accesskit::Role,
    graphics::{Rect, text::FontMgr},
    widgets::{Slot, Widget},
};
use std::path::PathBuf;

#[track_caller]
fn labels(window: &SplitsEditorWindow, fonts: &FontContext) -> Vec<String> {
    let mut panel = window.auto_splitter.catalog.build();
    let bounds = Rect::from_xywh(0.0, 0.0, 800.0, 1000.0);
    panel
        .layout(fonts, bounds)
        .expect("catalog content lays out with CPU fonts");
    let mut builder = AccessibilityBuilder::new("fixture", bounds);
    let mut nodes = Vec::new();
    panel.append_accessibility(&mut builder, &mut Vec::new(), &mut nodes);
    builder
        .finish(nodes)
        .into_parts()
        .0
        .nodes
        .into_iter()
        .filter_map(|(_, node)| {
            (if node.role() == Role::Label {
                node.value()
            } else {
                node.label()
            })
            .map(str::to_owned)
        })
        .collect()
}

#[test]
fn catalog_content_uses_supplied_language_and_preserves_authored_diagnostics() {
    let fonts = FontContext::new(FontMgr::new());
    let mut editor = window();
    editor.auto_splitter.catalog.lookup_done = true;

    for &lang in SUPPORTED_LANGUAGES {
        for error in [
            CatalogError::InvalidDownload,
            CatalogError::NoDataDirectory,
            CatalogError::InvalidCatalog,
            CatalogError::Unavailable,
            CatalogError::Diagnostic("  module: <tag> 診断\r\n".into()),
        ] {
            let expected = catalog_error_text(&error, lang).to_owned();
            let diagnostic = error.to_string();
            let builtin = !matches!(error, CatalogError::Diagnostic(_));
            editor.auto_splitter.catalog.status = Some(Label::AutoSplitterUsingCached);
            editor.auto_splitter.catalog.error = Some(error);
            editor.auto_splitter_edit().refresh_catalog(lang);
            let text = labels(&editor, &fonts);

            for expected in [
                expected.as_str(),
                resolve(Label::UseLocalAutoSplitter, lang),
                resolve(Label::AutoSplitterUsingCached, lang),
            ] {
                assert!(text.iter().any(|label| label == expected));
            }

            if builtin {
                assert!(!text.contains(&diagnostic));
            }
        }

        editor.auto_splitter.catalog.status = None;
        editor.auto_splitter.catalog.error = None;
        editor.auto_splitter_edit().refresh_catalog(lang);

        assert!(
            labels(&editor, &fonts)
                .iter()
                .any(|text| text == resolve(Label::NoCompatibleAutoSplitters, lang))
        );

        const DESCRIPTION: &str = "  authored.module description 診断 <tag>  ";
        editor.auto_splitter.catalog.entry = Some(CatalogEntry {
            canonical_game: "authored.game".into(),
            description: DESCRIPTION.into(),
            website: None,
            url: "https://example.invalid/module.wasm".into(),
        });
        editor.auto_splitter_edit().refresh_catalog(lang);
        let text = labels(&editor, &fonts);
        assert!(text.iter().any(|label| label == DESCRIPTION));

        assert!(
            !text
                .iter()
                .any(|label| label == resolve(Label::NoCompatibleAutoSplitters, lang))
        );

        editor.auto_splitter.catalog.entry = None;
    }
}

#[test]
fn website_link_tracks_the_selected_catalog_entry() {
    let fonts = FontContext::new(FontMgr::new());
    let mut editor = window();
    let lang = editor.language.get();
    let mut actions = Slot::new(editor.auto_splitter.catalog.actions.clone());
    let bounds = Rect::from_wh(200.0, 300.0);

    // Two games may both have a Website action while navigating to different
    // pages. A cache keyed only by the presence of the button misses this.
    for (game, website) in [
        ("First", Some("https://example.org/first")),
        ("Second", Some("https://example.org/second")),
        ("Third", None),
    ] {
        editor.auto_splitter.catalog.entry = Some(CatalogEntry {
            canonical_game: game.into(),
            description: String::new(),
            website: website.map(Into::into),
            url: "https://example.org/module.wasm".into(),
        });
        editor.auto_splitter_edit().refresh_catalog(lang);
        actions.layout(&fonts, bounds).unwrap();
        let mut builder = AccessibilityBuilder::new("fixture", bounds);
        let mut nodes = Vec::new();
        actions.append_accessibility(&mut builder, &mut Vec::new(), &mut nodes);
        let tree = builder.finish(nodes).into_parts().0;
        let link = tree
            .nodes
            .iter()
            .find(|(_, node)| node.label() == Some(resolve(Label::AutoSplitterWebsite, lang)));
        assert_eq!(
            link.map(|(_, node)| (node.role(), node.url())),
            website.map(|url| (Role::Link, Some(url)))
        );
    }
}

#[test]
fn local_catalog_refresh_preserves_control_focus_drafts_and_error_visibility() {
    let fonts = FontContext::new(FontMgr::new());
    let mut editor = window();
    editor.auto_splitter.catalog.local_override.set(true);
    editor
        .auto_splitter
        .auto_splitter_settings
        .active_runtime_path = Some(PathBuf::from("fixture.wasm"));
    const DRAFT: &str = "  local.モジュール.wasm  ";
    editor
        .auto_splitter
        .auto_splitter_path
        .with_field_mut(|field| {
            field.input.select_all();
            field.input.insert_text(DRAFT);
        });
    editor.auto_splitter_edit().refresh_catalog(Lang::English);
    let mut controls = Slot::new(editor.auto_splitter.catalog.local_controls.clone());
    let mut actions = Slot::new(editor.auto_splitter.catalog.actions.clone());
    assert!(controls.focus_first());
    assert!(actions.focus_first());

    for &lang in SUPPORTED_LANGUAGES {
        for hidden in [true, false] {
            let status = if hidden {
                Label::AutoSplitterCatalogFailed
            } else {
                Label::AutoSplitterUsingCached
            };

            editor.auto_splitter.catalog.status = Some(status);
            editor.auto_splitter.catalog.error =
                Some(CatalogError::Diagnostic("module.diagnostic".into()));
            editor.auto_splitter_edit().refresh_catalog(lang);
            let text = labels(&editor, &fonts);

            assert_eq!(
                text.iter().any(|label| label == resolve(status, lang)),
                !hidden
            );

            assert_eq!(
                text.iter().any(|label| label == "module.diagnostic"),
                !hidden
            );

            assert!(editor.auto_splitter.catalog.local_controls_initialized);
            assert!(controls.has_focus());
            assert!(actions.has_focus());
            assert_eq!(editor.auto_splitter.auto_splitter_path.text(), DRAFT);
            assert!(editor.auto_splitter.catalog.active);
            assert!(matches!(
                editor.auto_splitter.catalog.actions_state.as_ref(),
                Some(CatalogActions {
                    primary: Some(SplitsEditorCommand::AutoSplitter(
                        AutoSplitterCommand::DeactivateAutoSplitter
                    )),
                    enabled: true,
                    website: None,
                })
            ));
        }
    }

    // The model's undo history belongs to the portable editing engine; macOS
    // edits text natively (`livesplit_gui::text_input::NATIVE_EDITING`).
    #[cfg(not(target_os = "macos"))]
    editor
        .auto_splitter
        .auto_splitter_path
        .with_field_mut(|field| {
            assert!(field.input.undo());
            assert_eq!(field.input.text(), "");
            assert!(field.input.redo());
            assert_eq!(field.input.text(), DRAFT);
        });
}
