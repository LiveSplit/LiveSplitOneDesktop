//! CPU metadata and variable-content contracts with explicit language inputs.
//!
//! Fixtures own shared field models and fonts. They never publish preferences,
//! create native windows/popups or apply editor mutations; caller drafts and undo
//! history must survive rebuilding the surrounding localized content.

use crate::{
    localization::{Label, LiveLanguage, SUPPORTED_LANGUAGES, resolve},
    windows::{
        EditorControls,
        splits_editor_window::{
            action::SplitsEditorAction,
            layout::SPLITS_EDITOR_COLUMN_WIDTH,
            metadata::{
                MetadataInputHandles, build_splits_editor_metadata_section,
                metadata_text_input_handle,
            },
            speedrun_com::Fields,
            variables::{VariablesTable, variable_row_input_handles_from_values},
        },
    },
};
use livesplit_gui::{
    AccessibilityBuilder, FontContext, PopupSourceId,
    accesskit::{self, Role, TreeUpdate},
    graphics::{Rect, surfaces, text::FontMgr},
    text_input::TextInputContent,
    theme::{Appearance, LiveAppearance},
    widgets::{PopupMenuEntry, PopupMenuHandle, Widget},
};

fn content_tree(content: &mut impl Widget<SplitsEditorAction>, fonts: &FontContext) -> TreeUpdate {
    // Wide logical bounds keep all fixture fields visible without a desktop.
    let bounds = Rect::from_xywh(0.0, 0.0, 1000.0, 500.0);
    content
        .layout(fonts, bounds)
        .expect("fixture content lays out with CPU fonts");
    let mut builder = AccessibilityBuilder::new("fixture", bounds);
    let mut nodes = Vec::new();
    content.append_accessibility(&mut builder, &mut Vec::new(), &mut nodes);
    builder.finish(nodes).into_parts().0
}

#[test]
fn metadata_icon_text_uses_supplied_language_without_changing_field_drafts_or_history() {
    let fonts = FontContext::new(FontMgr::new());

    let inputs = MetadataInputHandles {
        game_name: metadata_text_input_handle(
            "field.game",
            "game.placeholder",
            "original.game".into(),
            TextInputContent::Text,
            Appearance::Dark,
        ),
        category_name: metadata_text_input_handle(
            "field.category",
            "category.placeholder",
            "  authored.カテゴリー  ".into(),
            TextInputContent::Text,
            Appearance::Dark,
        ),
        offset: metadata_text_input_handle(
            "field.offset",
            "offset.placeholder",
            "0:00".into(),
            TextInputContent::Number,
            Appearance::Dark,
        ),
        attempts: metadata_text_input_handle(
            "field.attempts",
            "attempts.placeholder",
            "17".into(),
            TextInputContent::Number,
            Appearance::Dark,
        ),
    };

    const DRAFT: &str = "  uncommitted.ゲーム <tag>  ";
    inputs.game_name.with_field_mut(|field| {
        field.input.select_all();
        field.input.insert_text(DRAFT);
    });
    let image = surfaces::raster_n32_premul((2, 2))
        .expect("the CPU fixture image allocates")
        .image_snapshot();

    for &lang in SUPPORTED_LANGUAGES {
        for has_icon in [false, true] {
            let mut content = build_splits_editor_metadata_section(
                has_icon.then(|| image.clone()),
                PopupMenuHandle::new(Vec::<PopupMenuEntry>::new()),
                PopupSourceId::new(),
                inputs.clone(),
                lang,
                Appearance::Dark,
                &EditorControls::for_tests(),
            );

            let tree = content_tree(&mut content, &fonts);

            assert_eq!(
                tree.nodes
                    .iter()
                    .any(|(_, node)| node.label() == Some(resolve(Label::NoGameIcon, lang))),
                !has_icon,
            );

            for label in [
                "field.game",
                "field.category",
                "field.offset",
                "field.attempts",
            ] {
                assert!(
                    tree.nodes
                        .iter()
                        .any(|(_, node)| node.label() == Some(label))
                );
            }

            let icon = tree
                .nodes
                .iter()
                .find(|(_, node)| {
                    node.role() == Role::Button
                        && node.label() == Some(resolve(Label::ChooseGameIconTitle, lang))
                })
                .unwrap();
            assert!(icon.1.supports_action(accesskit::Action::ShowContextMenu));
            assert!(content.focus_first());
            let icon_bounds = content.focused_rect().unwrap();
            assert_eq!(icon_bounds.width(), SPLITS_EDITOR_COLUMN_WIDTH);
            assert_eq!(icon_bounds.height(), SPLITS_EDITOR_COLUMN_WIDTH);
            assert!(content.advance_focus_within(false));
            let focused = content_tree(&mut content, &fonts);

            assert!(
                focused
                    .nodes
                    .iter()
                    .any(|(id, node)| *id == focused.focus && node.label() == Some("field.game"))
            );

            assert_eq!(inputs.game_name.text(), DRAFT);
            assert_eq!(inputs.category_name.text(), "  authored.カテゴリー  ");
            assert_eq!(inputs.offset.text(), "0:00");
            assert_eq!(inputs.attempts.text(), "17");
        }

        inputs.game_name.with_field_mut(|field| {
            assert_eq!(field.data.stored_value.borrow().as_str(), "original.game");
            // The model's undo history belongs to the portable editing engine; macOS
            // edits text natively (`livesplit_gui::text_input::NATIVE_EDITING`).
            #[cfg(not(target_os = "macos"))]
            {
                assert!(field.input.undo());
                assert_eq!(field.input.text(), "original.game");
                assert!(field.input.redo());
                assert_eq!(field.input.text(), DRAFT);
            }
        });
    }
}

#[test]
fn variable_content_uses_supplied_language_and_retains_authored_models() {
    let fonts = FontContext::new(FontMgr::new());
    const NAME: &str = "  authored.変数 <tag>  ";
    const DRAFT: &str = "  edited.value 診断  ";
    let rows = [variable_row_input_handles_from_values(
        NAME,
        "original.value",
        Appearance::Dark,
    )];
    rows[0].value.with_field_mut(|field| {
        field.input.select_all();
        field.input.insert_text(DRAFT);
    });

    for &lang in SUPPORTED_LANGUAGES {
        let (_, mut empty) = VariablesTable::mount(
            &[],
            &Fields::default(),
            &LiveLanguage::new(lang).reader(),
            &LiveAppearance::new(Appearance::Dark).reader(),
            &EditorControls::for_tests(),
        );

        let empty_tree = content_tree(&mut empty, &fonts);

        assert!(
            empty_tree
                .nodes
                .iter()
                .any(|(_, node)| node.label() == Some(resolve(Label::NoVariables, lang)))
        );

        let (_, mut content) = VariablesTable::mount(
            &rows,
            &Fields::default(),
            &LiveLanguage::new(lang).reader(),
            &LiveAppearance::new(Appearance::Dark).reader(),
            &EditorControls::for_tests(),
        );

        let tree = content_tree(&mut content, &fonts);

        assert!(
            tree.nodes
                .iter()
                .any(|(_, node)| node.label() == Some(NAME))
        );

        assert!(
            !tree
                .nodes
                .iter()
                .any(|(_, node)| node.label() == Some(resolve(Label::NoVariables, lang)))
        );

        assert_eq!(rows[0].name.as_ref(), NAME);
        rows[0].value.with_field_mut(|field| {
            assert_eq!(field.input.text(), DRAFT);
            // The model's undo history belongs to the portable editing engine; macOS
            // edits text natively (`livesplit_gui::text_input::NATIVE_EDITING`).
            #[cfg(not(target_os = "macos"))]
            {
                assert!(field.input.undo());
                assert_eq!(field.input.text(), "original.value");
                assert!(field.input.redo());
                assert_eq!(field.input.text(), DRAFT);
            }
        });
    }
}
