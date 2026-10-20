//! Metadata model snapshots and reconstructed card paint from explicit owners.
//!
//! The parent owns CPU editor fixtures. These cases retain real models and shell
//! routing without native windows, global publication, configuration I/O or menus;
//! appearance changes must not become edits, validation resets or history resets.

use livesplit_gui::WindowPresentation;

use crate::{
    localization::{Label, LiveLanguage, resolve},
    window_commands::SplitsEditorWindowCommand,
    windows::{
        WindowWidget,
        splits_editor_window::{
            SplitsEditorWindow,
            controller::tests::{
                shell_appearance_tests::{
                    HEIGHT, PIXEL_BYTES, WIDTH, assert_only_slot_paint_changed, paint, paint_slot,
                    tree,
                },
                window_with_appearance_reader,
            },
            metadata::{
                MetadataInputHandles, build_splits_editor_metadata_section,
                metadata_text_input_handle,
            },
            style::splits_editor_body_style,
        },
    },
};
use livesplit_core::Lang;
use livesplit_gui::{
    FontContext, PopupSourceId,
    accesskit::{Action, ActionRequest, Role, TreeId},
    skia_safe::{Color, FontMgr, surfaces},
    theme::{Appearance, FONT_SIZE_TEXT_BOX, LiveAppearance},
    widgets::{PopupMenuEntry, PopupMenuHandle, TextInputChrome, Widget, WidgetSlot},
};

fn inputs() -> MetadataInputHandles {
    let field = |label, align_end| {
        metadata_text_input_handle(
            label,
            "fixture.placeholder",
            "fixture.value".into(),
            align_end,
            Appearance::Dark,
        )
    };
    MetadataInputHandles {
        game_name: field("fixture.game", false),
        category_name: field("fixture.category", false),
        offset: field("fixture.offset", true),
        attempts: field("fixture.attempts", true),
    }
}

fn assert_card_fill(pixels: &[u8], appearance: Appearance, origin: (usize, usize)) {
    // Inside the card's twelve-pixel padding, away from border/text/image.
    const INSET: usize = 6;
    let offset = ((origin.1 + INSET) * WIDTH as usize + origin.0 + INSET) * PIXEL_BYTES;
    let fill = appearance.card_style().fill;
    assert_eq!(
        &pixels[offset..offset + PIXEL_BYTES],
        &[fill.r(), fill.g(), fill.b(), fill.a()]
    );
}

fn assert_fields(editor: &SplitsEditorWindow, appearance: Appearance) {
    let expected = appearance.text_input_style(FONT_SIZE_TEXT_BOX);
    for (handle, align_end) in [
        (&editor.metadata.game_name, false),
        (&editor.metadata.category_name, false),
        (&editor.metadata.offset, true),
        (&editor.metadata.attempts, true),
    ] {
        handle.with_field_mut(|field| {
            let style = field.data.style(&field.input);
            assert_eq!(style.text_font_size, expected.text_font_size);
            assert_eq!(style.label_font_size, expected.label_font_size);
            assert_eq!(
                (style.padding_x, style.padding_y),
                (expected.padding_x, expected.padding_y)
            );
            assert_eq!(
                [
                    style.colors.fill,
                    style.colors.text,
                    style.colors.border,
                    style.colors.focused_border,
                    style.colors.selection,
                    style.colors.unfocused_selection
                ],
                [
                    expected.colors.fill,
                    expected.colors.text,
                    expected.colors.border,
                    expected.colors.focused_border,
                    expected.colors.selection,
                    expected.colors.unfocused_selection
                ]
            );
            assert_eq!(style.invalid, field.data.invalid);
            assert!(
                style.single_line_text_align
                    == if align_end {
                        livesplit_gui::text_input::TextInputSingleLineAlign::End
                    } else {
                        livesplit_gui::text_input::TextInputSingleLineAlign::Start
                    }
            );
        });
    }
}

#[test]
fn metadata_cards_capture_each_palette_for_images_and_placeholders_without_restyling_models() {
    let fonts = FontContext::new(FontMgr::new());
    let mut surface = surfaces::raster_n32_premul((2, 2)).expect("the tiny CPU icon allocates");
    surface.canvas().clear(Color::RED);
    let image = surface.image_snapshot();
    for has_icon in [false, true] {
        let inputs = inputs();
        let build = |appearance| {
            build_splits_editor_metadata_section(
                has_icon.then(|| image.clone()),
                PopupMenuHandle::new(Vec::<PopupMenuEntry>::new()),
                PopupSourceId::new(),
                inputs.clone(),
                Lang::Japanese,
                appearance,
                &livesplit_gui::PopupCommandQueue::new().producer(),
            )
        };
        let mut owner = LiveAppearance::new(Appearance::Dark);
        let mut retained = build(owner.get());
        let dark = paint(&mut retained, &fonts);
        assert_card_fill(&dark, Appearance::Dark, (0, 0));
        let initial = tree(&retained).into_parts().0;
        for appearance in [Appearance::Light, Appearance::Dark, Appearance::Light] {
            owner.set(appearance);
            assert!(paint(&mut retained, &fonts) == dark);
            let mut refreshed = build(owner.get());
            let pixels = paint(&mut refreshed, &fonts);
            assert_card_fill(&pixels, appearance, (0, 0));
            if appearance == Appearance::Dark {
                assert!(pixels == dark);
            } else {
                assert!(pixels != dark);
            }
            let current = tree(&refreshed).into_parts().0;
            for label in [
                "fixture.game",
                "fixture.category",
                "fixture.offset",
                "fixture.attempts",
            ] {
                let bounds = |tree: &livesplit_gui::accesskit::TreeUpdate| {
                    tree.nodes
                        .iter()
                        .find(|(_, node)| node.label() == Some(label))
                        .and_then(|(_, node)| node.bounds())
                        .expect("metadata fields expose bounds")
                };
                assert_eq!(bounds(&current), bounds(&initial));
            }
            inputs.game_name.with_field_mut(|field| {
                assert_eq!(
                    field.data.style.colors.fill,
                    Appearance::Dark.input_fill_color()
                );
                assert_eq!(field.input.text(), "fixture.value");
            });
        }
        drop(owner);
        assert!(paint(&mut retained, &fonts) == dark);
    }
}

fn assert_icon_column_changes(
    before: &[u8],
    after: &[u8],
    game_bounds: livesplit_gui::accesskit::Rect,
    action_bounds: &[livesplit_gui::accesskit::Rect],
    table_before: &[u8],
    table_after: &[u8],
) {
    // The 160-pixel icon tile plus the 16-pixel gap before the body. Include
    // its existing shadow. The separately reconstructed action buttons may also
    // capture new styles. The separately drawn table accounts for its own paint;
    // metadata fields, tabs and footer must remain exact everywhere else.
    const ICON_SIDE: f64 = 160.0;
    const BODY_GAP: f64 = 16.0;
    assert_eq!(before.len(), WIDTH as usize * HEIGHT as usize * PIXEL_BYTES);
    assert_eq!(after.len(), before.len());
    assert_eq!(table_before.len(), before.len());
    assert_eq!(table_after.len(), before.len());
    assert!(
        before != after,
        "rebuilding must capture the owner's new card palette"
    );
    for (index, (old, new)) in before
        .as_chunks::<PIXEL_BYTES>()
        .0
        .iter()
        .zip(after.as_chunks::<PIXEL_BYTES>().0)
        .enumerate()
    {
        if old != new {
            let x = (index % WIDTH as usize) as f64;
            let y = (index / WIDTH as usize) as f64;
            if !((x < game_bounds.x0 && y < game_bounds.y0 + ICON_SIDE + BODY_GAP)
                || action_bounds.iter().any(|bounds| {
                    x >= bounds.x0 && x < bounds.x1 && y >= bounds.y0 && y < bounds.y1
                }))
            {
                let offset = index * PIXEL_BYTES;
                assert_eq!(
                    old,
                    &table_before[offset..offset + PIXEL_BYTES],
                    "old changed pixel belongs to the table at ({x}, {y})"
                );
                assert_eq!(
                    new,
                    &table_after[offset..offset + PIXEL_BYTES],
                    "new changed pixel belongs to the table at ({x}, {y})"
                );
            }
        }
    }
}

#[test]
fn editor_metadata_refresh_uses_its_owner_without_restyling_fields_or_losing_drafts() {
    let fonts = FontContext::new(FontMgr::new());
    let language = LiveLanguage::new(Lang::Japanese);
    let mut owner = LiveAppearance::new(Appearance::Dark);
    let mut other = LiveAppearance::new(Appearance::Light);
    let mut editor = window_with_appearance_reader(&language, owner.reader());
    let mut independent = window_with_appearance_reader(&language, other.reader());
    assert_fields(&editor, Appearance::Dark);
    assert_fields(&independent, Appearance::Light);
    paint(&mut editor.shell.root, &fonts);
    let (initial, paths) = tree(&editor.shell.root).into_parts();
    let find = |label| {
        initial
            .nodes
            .iter()
            .find(|(_, node)| node.label() == Some(resolve(label, language.get())))
            .expect("the real editor exposes localized metadata/footer nodes")
    };
    let (cancel, _) = find(Label::Cancel);
    let cancel = *cancel;
    let game_bounds = find(Label::Game)
        .1
        .bounds()
        .expect("the game input has bounds");
    let request = |action| ActionRequest {
        action,
        target_tree: TreeId::ROOT,
        target_node: cancel,
        data: None,
    };
    editor
        .shell
        .root
        .handle_accessibility_action(&paths[&cancel], &request(Action::Focus));
    let original = editor.metadata.game_name.text();
    const DRAFT: &str = "  metadata.ゲーム 🔒  ";
    editor.metadata.game_name.with_field_mut(|field| {
        field.input.select_all();
        field.input.insert_text(DRAFT);
    });
    editor.metadata.offset.with_field_mut(|field| {
        field
            .input
            .set_text_and_reset_history("invalid.fixture".into());
        field.data.invalid = true;
    });
    let suggestions = editor
        .metadata
        .category_name
        .with_field_mut(|field| field.data.suggestions.borrow().clone());
    let captured = paint(&mut editor.shell.root, &fonts);
    let captured_table = paint_slot(&editor.shell.editor_panel, &fonts);
    let independent_pixels = paint(&mut independent.shell.root, &fonts);
    owner.set(Appearance::Light);
    assert_only_slot_paint_changed(
        &captured,
        &paint(&mut editor.shell.root, &fonts),
        &captured_table,
        &paint_slot(&editor.shell.editor_panel, &fonts),
    );
    editor.theme_changed();
    let refreshed = paint(&mut editor.shell.root, &fonts);
    let action_bounds: Vec<_> = tree(&WidgetSlot::new(editor.shell.action_panel.clone()))
        .into_parts()
        .0
        .nodes
        .iter()
        .filter(|(_, node)| node.role() == Role::Button)
        .filter_map(|(_, node)| node.bounds())
        .collect();
    assert_icon_column_changes(
        &captured,
        &refreshed,
        game_bounds,
        &action_bounds,
        &captured_table,
        &paint_slot(&editor.shell.editor_panel, &fonts),
    );
    let padding = splits_editor_body_style(Appearance::Dark).padding;
    assert_card_fill(
        &refreshed,
        Appearance::Light,
        (padding.left as usize, padding.top as usize),
    );
    assert_fields(&editor, Appearance::Dark);
    assert!(paint(&mut independent.shell.root, &fonts) == independent_pixels);
    let (current, current_paths) = tree(&editor.shell.root).into_parts();
    assert_eq!(current.focus, cancel);
    assert_eq!(current_paths[&cancel], paths[&cancel]);
    assert_eq!(
        current
            .nodes
            .iter()
            .find(|(id, _)| *id == cancel)
            .and_then(|(_, node)| node.bounds()),
        initial
            .nodes
            .iter()
            .find(|(id, _)| *id == cancel)
            .and_then(|(_, node)| node.bounds())
    );
    owner.set(Appearance::Dark);
    editor.theme_changed();
    assert!(paint(&mut editor.shell.root, &fonts) == captured);
    editor.metadata.game_name.with_field_mut(|field| {
        assert_eq!(field.input.text(), DRAFT);
        assert_eq!(field.data.stored_value.borrow().as_str(), original);
        assert!(field.input.undo());
        assert_eq!(field.input.text(), original);
        assert!(field.input.redo());
        assert_eq!(field.input.text(), DRAFT);
    });
    editor.metadata.offset.with_field_mut(|field| {
        assert!(field.data.invalid);
        assert_eq!(field.input.text(), "invalid.fixture");
    });
    editor
        .metadata
        .category_name
        .with_field_mut(|field| assert_eq!(*field.data.suggestions.borrow(), suggestions));
    let mut fresh = window_with_appearance_reader(&language, other.reader());
    assert!(paint(&mut fresh.shell.root, &fonts) == independent_pixels);
    drop(owner);
    other.set(Appearance::Dark);
    independent.theme_changed();
    assert!(paint(&mut independent.shell.root, &fonts) != independent_pixels);
    assert!(paint(&mut editor.shell.root, &fonts) == captured);
    assert!(matches!(
        editor
            .handle_accessibility_action(&current_paths[&cancel], &request(Action::Click))
            .message,
        Some(SplitsEditorWindowCommand::Cancel)
    ));
    // Password and other field semantics are not imported into ordinary metadata.
    assert!(
        current
            .nodes
            .iter()
            .filter(|(_, node)| node.label() == Some(resolve(Label::Game, language.get())))
            .all(|(_, node)| node.role() == Role::TextInput)
    );
}
