//! Captured auto-splitter model/panel styles and bindings at real rebuild calls.
//!
//! The parent supplies CPU editors without activating a module. Fixtures replace
//! only the settings panel, keep runtime/persistence separate and never dispatch
//! native chooser or popup events. Application commands are inspected as values.

use crate::localization::LanguageHandle;
use livesplit_gui::{PopupCommandQueue, WindowPresentation, text_input::TextInputSingleLineAlign};
use std::iter;

use crate::{
    localization::{Label, LiveLanguage, resolve},
    windows::splits_editor_window::{
        SplitsEditorWindow,
        action::{SplitsEditorAction, SplitsEditorCommand, SplitsEditorTab},
        auto_splitter::{
            AutoSplitterCommand, AutoSplitterSettingBinding, AutoSplitterSettingTextChrome,
            auto_splitter_compact_text_input_handle, auto_splitter_setting_text_input_handle,
        },
        controller::tests::{
            shell_appearance_tests::{
                ButtonReference, HEIGHT, PIXEL_BYTES, WIDTH, assert_button_paint, paint,
                paint_slot, rasterize, tree,
            },
            window_with_appearance, window_with_appearance_reader,
        },
        layout::FixedSize,
        style::splits_editor_body_style,
        util::sync_text_input,
    },
};
use livesplit_core::Lang;
use livesplit_gui::{
    FontContext,
    accesskit::{Action, ActionRequest, Role, TreeId},
    skia_safe::{FontMgr, Rect},
    text_input::TextInputStyle,
    theme::{Appearance, FONT_SIZE_CONTROL, FONT_SIZE_HIDDEN, LiveAppearance},
    widgets::{
        ButtonData, ButtonWidget, Card, CollapsibleHandle, DropdownHandle, Row, TextInputChrome,
        TextInputHandle, TextInputWidget, ToggleHandle, Widget, WidgetSlot,
    },
};

fn populate(editor: &mut SplitsEditorWindow) {
    editor
        .auto_splitter
        .auto_splitter_settings
        .active_runtime_path = Some("fixture.wasm".into());
    editor.auto_splitter.auto_splitter_settings.bindings = vec![
        AutoSplitterSettingBinding::Title {
            key: "root".into(),
            description: "module.root".into(),
            tooltip: None,
            heading_level: 0,
            handle: CollapsibleHandle::new(true),
        },
        AutoSplitterSettingBinding::Bool {
            key: "bool".into(),
            description: "module.bool".into(),
            tooltip: Some("module.help".into()),
            default_value: false,
            handle: ToggleHandle::new(true),
        },
        AutoSplitterSettingBinding::Title {
            key: "nested".into(),
            description: "module.nested".into(),
            tooltip: None,
            heading_level: 1,
            handle: CollapsibleHandle::new(true),
        },
        AutoSplitterSettingBinding::Choice {
            key: "choice".into(),
            description: "module.choice".into(),
            tooltip: None,
            default_option_key: "b".into(),
            option_keys: vec!["a".into(), "b".into()],
            handle: DropdownHandle::new(["module.α", "module.β"], Some(1)),
        },
        AutoSplitterSettingBinding::TextInput {
            key: "text".into(),
            description: "module.text".into(),
            tooltip: None,
            default_value: "module.default".into(),
            handle: auto_splitter_compact_text_input_handle(
                "",
                "original".into(),
                editor.appearance.get(),
            ),
        },
        AutoSplitterSettingBinding::FileSelect {
            key: "file".into(),
            description: "module.file".into(),
            tooltip: None,
            filters: Vec::new(),
            handle: auto_splitter_setting_text_input_handle(
                "fixture.dat".into(),
                Lang::Japanese,
                editor.appearance.get(),
            ),
        },
    ];
    editor
        .auto_splitter
        .auto_splitter_settings
        .reset_enabled
        .set(true);
    editor
        .auto_splitter_edit()
        .refresh_auto_splitter_settings_panel();
}

fn assert_buttons(
    root: &mut impl Widget<SplitsEditorAction>,
    fonts: &FontContext,
    appearance: Appearance,
    language: &LanguageHandle,
    enabled: bool,
) {
    let pixels = paint(root, fonts);
    let (state, paths) = tree(root).into_parts();

    for command in [
        SplitsEditorCommand::AutoSplitter(AutoSplitterCommand::ChooseAutoSplitterSettingFile(
            "file".into(),
        )),
        SplitsEditorCommand::AutoSplitter(AutoSplitterCommand::ResetAutoSplitterSettings),
    ] {
        let action = command.clone().with_language(language);
        let (id, node) = state
            .nodes
            .iter()
            .find(|(_, node)| node.role() == Role::Button && node.label() == Some(action.label()))
            .expect("the panel exposes its localized file/reset button");
        // The file button keeps its fixed 96x32 cell, whereas reset is intrinsic.
        // Both use the existing dialog palette without changing their own layout.
        let bounds = node.bounds().expect("panel buttons expose bounds");
        let is_reset = matches!(
            command,
            SplitsEditorCommand::AutoSplitter(AutoSplitterCommand::ResetAutoSplitterSettings)
        );

        if is_reset {
            assert_button_paint(
                &pixels,
                bounds,
                action,
                Appearance::Dark,
                enabled,
                fonts,
                ButtonReference::Measured(appearance.dialog_button_style()),
            );
        } else {
            assert_eq!((bounds.width(), bounds.height()), (96.0, 32.0));
            let expected = rasterize(|canvas| {
                canvas.clear(Appearance::Dark.panel_background_color());
                let mut reference =
                    ButtonWidget::with_style(action, appearance.dialog_button_style());
                reference
                    .layout(
                        fonts,
                        Rect::new(
                            bounds.x0 as f32,
                            bounds.y0 as f32,
                            bounds.x1 as f32,
                            bounds.y1 as f32,
                        ),
                    )
                    .expect("the fixed reference button lays out");
                reference
                    .draw(canvas, fonts, false)
                    .expect("the fixed reference button draws");
            });
            assert!(bounds.y1 <= f64::from(HEIGHT));

            for y in bounds.y0.floor() as usize..bounds.y1.ceil() as usize {
                let start = (y * WIDTH as usize + bounds.x0.floor() as usize) * PIXEL_BYTES;
                let end = (y * WIDTH as usize + bounds.x1.ceil() as usize) * PIXEL_BYTES;
                assert_eq!(&pixels[start..end], &expected[start..end]);
            }
        }

        let update = root.handle_accessibility_action(
            &paths[id],
            &ActionRequest {
                action: Action::Click,
                target_tree: TreeId::ROOT,
                target_node: *id,
                data: None,
            },
        );
        let expected = (!is_reset || enabled).then_some(command);
        assert!(update.message.map(|action| action.command) == expected);
    }
}

#[test]
fn settings_panel_captures_owner_at_rebuild_without_restoring_or_replacing_binding_models() {
    let fonts = FontContext::new(FontMgr::new());
    let language = LiveLanguage::new(Lang::Japanese);
    let mut owner = LiveAppearance::new(Appearance::Dark);
    let mut editor = window_with_appearance_reader(&language, owner.reader());
    let mut independent = window_with_appearance(&language, Appearance::Light);
    populate(&mut editor);
    populate(&mut independent);
    let slot = editor
        .auto_splitter
        .auto_splitter_settings
        .settings_panel
        .clone();
    let mut root = Card::with_style(
        WidgetSlot::new(slot.clone()),
        splits_editor_body_style(Appearance::Dark),
    );
    let mut other_root = Card::with_style(
        WidgetSlot::new(
            independent
                .auto_splitter
                .auto_splitter_settings
                .settings_panel
                .clone(),
        ),
        splits_editor_body_style(Appearance::Dark),
    );
    assert_buttons(
        &mut root,
        &fonts,
        Appearance::Dark,
        &language.reader(),
        true,
    );
    let independent_pixels = paint(&mut other_root, &fonts);
    let AutoSplitterSettingBinding::TextInput { handle: text, .. } =
        &editor.auto_splitter.auto_splitter_settings.bindings[4]
    else {
        panic!("the fixture contains its text binding");
    };

    let text = text.clone();
    text.with_field_mut(|field| {
        field.input.select_all();
        field.input.insert_text("uncommitted draft");
        field.input.set_selection(2, 6);
    });
    let stored = editor
        .auto_splitter
        .auto_splitter_settings
        .settings_map
        .clone();
    let captured = paint_slot(&slot, &fonts);
    let geometry = |root: &Card<SplitsEditorAction>| {
        tree(root)
            .into_parts()
            .0
            .nodes
            .iter()
            .filter_map(|(_, node)| node.bounds())
            .collect::<Vec<_>>()
    };

    let original_bounds = geometry(&root);

    for appearance in [Appearance::Light, Appearance::Dark, Appearance::Light] {
        owner.set(appearance);
        assert_eq!(paint_slot(&slot, &fonts), captured);
        text.with_field_mut(|field| {
            assert_eq!(field.input.selected_text().as_deref(), Some("comm"))
        });
        editor
            .auto_splitter_edit()
            .refresh_auto_splitter_settings_panel();
        assert_buttons(&mut root, &fonts, appearance, &language.reader(), true);
        assert_eq!(geometry(&root), original_bounds);
        assert_eq!(paint(&mut other_root, &fonts), independent_pixels);
        assert!(
            editor
                .auto_splitter
                .auto_splitter_settings
                .settings_map
                .is_unchanged(&stored)
        );
        text.with_field_mut(|field| {
            assert_eq!(field.input.text(), "uncommitted draft");
            assert!(field.input.undo());
            assert_eq!(field.input.text(), "original");
            assert!(field.input.redo());
            field.input.set_selection(2, 6);
        });
        // Each iteration's mounted snapshot is now the new capture. Restoration
        // is tested by rebuilding again, never by mutating the previous style.
        owner.set(Appearance::Dark);
        editor
            .auto_splitter_edit()
            .refresh_auto_splitter_settings_panel();
        paint(&mut root, &fonts);
        text.with_field_mut(|field| field.input.set_selection(2, 6));
        assert_eq!(paint_slot(&slot, &fonts), captured);
    }
    editor
        .auto_splitter
        .auto_splitter_settings
        .reset_enabled
        .set(false);
    assert_buttons(
        &mut root,
        &fonts,
        Appearance::Dark,
        &language.reader(),
        false,
    );
    assert!(
        editor
            .auto_splitter
            .auto_splitter_settings
            .bindings
            .iter()
            .filter_map(|binding| match binding {
                AutoSplitterSettingBinding::Title { handle, .. } => Some(handle.get()),
                _ => None,
            })
            .all(|expanded| expanded)
    );
    let AutoSplitterSettingBinding::Bool { handle, .. } =
        &editor.auto_splitter.auto_splitter_settings.bindings[1]
    else {
        panic!("the fixture contains its bool binding");
    };

    assert!(handle.get());
    let AutoSplitterSettingBinding::Choice { handle, .. } =
        &editor.auto_splitter.auto_splitter_settings.bindings[3]
    else {
        panic!("the fixture contains its choice binding");
    };

    assert_eq!(handle.selected_index(), Some(1));
    assert_eq!(handle.items(), ["module.α", "module.β"]);
    let (state, paths) = tree(&root).into_parts();
    let (id, _) = state
        .nodes
        .iter()
        .find(|(_, node)| {
            node.role() == Role::TextInput && node.value() == Some("uncommitted draft")
        })
        .expect("the retained text model remains accessible");
    let update = root.handle_accessibility_action(
        &paths[id],
        &ActionRequest {
            action: Action::Focus,
            target_tree: TreeId::ROOT,
            target_node: *id,
            data: None,
        },
    );
    assert!(update.message.is_none());
    assert!(root.has_focus());
    text.with_field_mut(|field| field.input.set_selection(2, 6));
    let focused = tree(&root).into_parts().0.focus;
    let retained = paint_slot(&slot, &fonts);
    let frame = root.frame_request();
    owner.set(Appearance::Light);
    assert_eq!(paint_slot(&slot, &fonts), retained);
    assert_eq!(tree(&root).into_parts().0.focus, focused);
    assert_eq!(root.frame_request(), frame);
    drop(owner);
    assert_eq!(paint_slot(&slot, &fonts), retained);
}

fn compact_reference_style(appearance: Appearance) -> TextInputStyle {
    // Expected compact path/text metrics in logical pixels, independent of the
    // production factory. The hidden label leaves room for the adjacent button.
    let mut style = appearance.text_input_style(FONT_SIZE_CONTROL);
    style.label_font_size = FONT_SIZE_HIDDEN;
    style.padding_x = 10.0;
    style.padding_y = 6.0;
    style.single_line_text_align = TextInputSingleLineAlign::Start;
    style
}

fn assert_compact_style(
    model: &TextInputHandle<AutoSplitterSettingTextChrome>,
    captured: Appearance,
) {
    model.with_field_mut(|field| {
        let actual = field.data.style(&field.input);
        let expected = compact_reference_style(captured);
        assert_eq!(
            [
                actual.label_font_size,
                actual.text_font_size,
                actual.padding_x,
                actual.padding_y,
                actual.border_width,
                actual.focused_border_width,
                actual.border_radius
            ],
            [
                expected.label_font_size,
                expected.text_font_size,
                expected.padding_x,
                expected.padding_y,
                expected.border_width,
                expected.focused_border_width,
                expected.border_radius
            ]
        );
        assert_eq!(
            [
                actual.colors.fill,
                actual.colors.text,
                actual.colors.placeholder,
                actual.colors.border,
                actual.colors.focused_border,
                actual.colors.selection,
                actual.colors.unfocused_selection
            ],
            [
                expected.colors.fill,
                expected.colors.text,
                expected.colors.placeholder,
                expected.colors.border,
                expected.colors.focused_border,
                expected.colors.selection,
                expected.colors.unfocused_selection
            ]
        );
        assert_eq!(actual.font_families, expected.font_families);
        assert!(actual.single_line_text_align == expected.single_line_text_align);
    });
}

fn text_models(editor: &SplitsEditorWindow) -> Vec<TextInputHandle<AutoSplitterSettingTextChrome>> {
    iter::once(editor.auto_splitter.auto_splitter_path.clone())
        .chain(
            editor
                .auto_splitter
                .auto_splitter_settings
                .bindings
                .iter()
                .filter_map(|binding| match binding {
                    AutoSplitterSettingBinding::TextInput { handle, .. }
                    | AutoSplitterSettingBinding::FileSelect { handle, .. } => Some(handle.clone()),
                    _ => None,
                }),
        )
        .collect()
}

#[test]
fn auto_splitter_text_models_capture_owner_styles_with_original_compact_paint() {
    let fonts = FontContext::new(FontMgr::new());
    let language = LiveLanguage::new(Lang::Japanese);

    for captured in [Appearance::Dark, Appearance::Light] {
        let mut owner = LiveAppearance::new(captured);
        let editor = window_with_appearance_reader(&language, owner.reader());
        let models = [
            (
                editor.auto_splitter.auto_splitter_path.clone(),
                resolve(Label::AutoSplitterPathPlaceholder, language.get()),
                "",
            ),
            (
                auto_splitter_compact_text_input_handle(
                    "module.placeholder",
                    "  module.value  ".into(),
                    owner.get(),
                ),
                "module.placeholder",
                "  module.value  ",
            ),
            (
                auto_splitter_setting_text_input_handle("".into(), language.get(), owner.get()),
                resolve(Label::AutoSplitterDefaultPlaceholder, language.get()),
                "",
            ),
        ];

        for (model, placeholder, original) in &models {
            assert_compact_style(model, captured);
            model.with_field_mut(|field| {
                assert_eq!(field.data.label(), "");
                assert_eq!(field.data.placeholder(), *placeholder);
                assert_eq!(field.input.text(), *original);
            });
            let reference = TextInputHandle::new(
                AutoSplitterSettingTextChrome {
                    placeholder: (*placeholder).to_owned(),
                    style: compact_reference_style(captured),
                },
                (*original).to_owned(),
                false,
            );
            // Keep the 32px adjacent-button height and a roomy fixed
            // input width. Both layouts are independent real text controllers.
            let build = |handle| {
                Row::new().push(FixedSize::new(
                    TextInputWidget::new(handle, &PopupCommandQueue::new().producer()),
                    520.0,
                    32.0,
                ))
            };

            let mut actual = build(model.clone());
            let mut expected = build(reference.clone());
            assert_eq!(paint(&mut actual, &fonts), paint(&mut expected, &fonts));
            assert!(actual.focus_first() && expected.focus_first());

            for handle in [model, &reference] {
                handle.with_field_mut(|field| {
                    field.input.select_all();
                    field.input.insert_text("é🔒中");
                    field.input.set_selection(2, 6);
                });
            }

            let pixels = paint(&mut actual, &fonts);
            assert_eq!(pixels, paint(&mut expected, &fonts));
            let bounds = tree(&actual)
                .into_parts()
                .0
                .nodes
                .iter()
                .filter_map(|(_, node)| node.bounds())
                .collect::<Vec<_>>();
            assert_eq!(
                bounds,
                tree(&expected)
                    .into_parts()
                    .0
                    .nodes
                    .iter()
                    .filter_map(|(_, node)| node.bounds())
                    .collect::<Vec<_>>()
            );
            assert_eq!(actual.frame_request(), expected.frame_request());
            owner.set(if captured == Appearance::Dark {
                Appearance::Light
            } else {
                Appearance::Dark
            });
            assert_compact_style(model, captured);
            assert_eq!(paint(&mut actual, &fonts), pixels);
            model.with_field_mut(|field| {
                assert_eq!(field.input.selected_text().as_deref(), Some("🔒"));
                assert!(field.input.undo());
                assert_eq!(field.input.text(), *original);
                assert!(field.input.redo());
                assert_eq!(field.input.text(), "é🔒中");
            });
            owner.set(captured);
        }

        drop(owner);

        for (model, _, _) in &models {
            assert_compact_style(model, captured);
        }
    }
}

#[test]
fn auto_splitter_text_models_keep_capture_and_history_through_editor_refresh_and_value_sync() {
    let language = LiveLanguage::new(Lang::Japanese);

    for captured in [Appearance::Dark, Appearance::Light] {
        let mut owner = LiveAppearance::new(captured);
        let mut editor = window_with_appearance_reader(&language, owner.reader());
        let independent = window_with_appearance(&language, captured);
        populate(&mut editor);
        let models = text_models(&editor);
        assert_eq!(models.len(), 3);
        let originals: Vec<_> = models.iter().map(TextInputHandle::text).collect();

        for model in &models {
            model.with_field_mut(|field| {
                field.input.select_all();
                field.input.insert_text("é🔒中");
                field.input.set_selection(2, 6);
            });
        }

        for appearance in [Appearance::Light, Appearance::Dark, Appearance::Light] {
            owner.set(appearance);

            for model in &models {
                // Equal-value sync must take its existing early return, keeping
                // selection and undo rather than reconstructing the model.
                sync_text_input(model, "é🔒中");
                model.with_field_mut(|field| {
                    assert_eq!(field.input.selected_text().as_deref(), Some("🔒"))
                });
            }

            editor.shell.active_tab = SplitsEditorTab::AutoSplitter;
            editor.theme_changed();

            for ((current, retained), original) in
                text_models(&editor).iter().zip(&models).zip(&originals)
            {
                assert_compact_style(current, captured);
                retained.with_field_mut(|field| {
                    assert_eq!(field.input.text(), "é🔒中");
                    assert!(field.input.undo());
                    assert_eq!(field.input.text(), original);
                    assert!(field.input.redo());
                    field.input.set_selection(2, 6);
                });
                assert_eq!(current.text(), retained.text());
            }

            assert_compact_style(&independent.auto_splitter.auto_splitter_path, captured);
            // New models take the newly supplied palette while retained models
            // keep their old snapshot. Runtime binding reuse follows that same
            // constructor boundary, without restyling in-place synchronization.
            let fresh = auto_splitter_compact_text_input_handle("", String::new(), owner.get());
            assert_compact_style(&fresh, appearance);
        }

        for model in &models {
            sync_text_input(model, "runtime.value");
            assert_eq!(model.text(), "runtime.value");
            assert_compact_style(model, captured);
        }

        drop(owner);

        for model in text_models(&editor) {
            assert_compact_style(&model, captured);
        }
    }
}
