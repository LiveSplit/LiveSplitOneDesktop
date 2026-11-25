//! Catalog content and button snapshots at their existing replacement boundaries.
//!
//! Fixtures supply metadata directly and never start lookup/download/website work.
//! Sampling real buttons on CPU must preserve status-only reuse, focus, ordering,
//! disabled activation and the empty local sidebar's reserved width.
//! Full content references use the expected text/toggle metrics; local input models
//! remain separate from the cached Open button's captured style.

use crate::{
    integrations::auto_splitter_catalog::{CatalogEntry, CatalogError},
    localization::{Label, resolve},
    ui::{
        auto_splitter_form::AutoSplitterSettingTextChrome,
        windows::editors::splits::{
            SplitsEditorWindow,
            auto_splitter::{
                AutoSplitterCommand,
                catalog::{CatalogActions, tests::window_with_appearance},
            },
            shell::{
                action::{SplitsEditorAction, SplitsEditorCommand},
                layout::SPLITS_EDITOR_SIDE_BUTTON_WIDTH,
            },
        },
    },
};
use livesplit_core::Lang;
use livesplit_gui::{
    AccessibilityBuilder, AccessibilityTreeState, FontContext, PopupCommandQueue,
    WindowPresentation,
    accesskit::{self, ActionRequest, Rect as AccesskitRect, Role, TreeId},
    graphics::{AlphaType, Color, ColorType, ImageInfo, Rect, surfaces, text::FontMgr},
    theme::{Appearance, FONT_SIZE_CONTROL, LiveAppearance},
    widgets::{
        Button, ButtonData, Column, Flexible, Row, Slot, TextBlock, TextInput, TextInputHandle,
        Toggle, ToggleHandle, VerticalAlign, Widget,
    },
};

// Enough logical space for primary/website buttons with the 8-pixel gap.
const WIDTH: i32 = 200;
const HEIGHT: i32 = 100;
type ButtonSnapshot = (String, AccesskitRect, [u8; 4]);

#[track_caller]
fn snapshot(editor: &SplitsEditorWindow, fonts: &FontContext) -> Vec<ButtonSnapshot> {
    let mut actions = Slot::new(editor.auto_splitter.catalog.actions.clone());
    let bounds = Rect::from_wh(WIDTH as f32, HEIGHT as f32);
    actions
        .layout(fonts, bounds)
        .expect("catalog actions lay out on CPU");
    let mut surface =
        surfaces::raster_n32_premul((WIDTH, HEIGHT)).expect("the bounded action surface allocates");
    surface.canvas().clear(Color::TRANSPARENT);
    actions
        .draw(surface.canvas(), fonts, false)
        .expect("catalog actions paint on CPU");
    let mut builder = AccessibilityBuilder::new("fixture", bounds);
    let mut nodes = Vec::new();
    actions.append_accessibility(&mut builder, &mut Vec::new(), &mut nodes);
    builder
        .finish(nodes)
        .into_parts()
        .0
        .nodes
        .iter()
        .filter(|(_, node)| matches!(node.role(), Role::Button | Role::Link))
        .map(|(_, node)| {
            let bounds = node.bounds().expect("catalog buttons expose bounds");
            // Sample the top fill at mid-width, above the label. A small left
            // inset can still overlap the rounded keyboard-focus border.
            const INSET: f64 = 4.0;
            let mut pixel = [0; 4];
            assert!(surface.canvas().read_pixels(
                &ImageInfo::new((1, 1), ColorType::RGBA8888, AlphaType::Premul),
                &mut pixel,
                4,
                (
                    ((bounds.x0 + bounds.x1) / 2.0) as i32,
                    (bounds.y0 + INSET) as i32
                )
            ));
            (
                node.label()
                    .expect("catalog buttons have localized labels")
                    .to_owned(),
                bounds,
                pixel,
            )
        })
        .collect()
}

fn entry() -> CatalogEntry {
    CatalogEntry {
        canonical_game: "fixture.game".into(),
        description: "fixture.description".into(),
        website: Some("https://example.invalid/website".into()),
        url: "https://example.invalid/module.wasm".into(),
    }
}

#[test]
fn catalog_actions_capture_owner_on_state_change_and_preserve_status_only_focus_and_width() {
    let fonts = FontContext::new(FontMgr::new());
    let lang = Lang::English;
    let mut owner = LiveAppearance::new(Appearance::Dark);
    let mut editor = window_with_appearance(owner.reader());
    editor.auto_splitter.catalog.entry = Some(entry());
    editor.auto_splitter_edit().refresh_catalog(lang);
    let mut actions = Slot::new(editor.auto_splitter.catalog.actions.clone());
    // Keyboard focus selects the hover fill. Re-establish the same visual state
    // after intentional replacement; status-only refreshes must retain it unaided.
    assert!(actions.focus_first());
    let dark = snapshot(&editor, &fonts);

    assert_eq!(
        dark.iter()
            .map(|(label, _, _)| label.as_str())
            .collect::<Vec<_>>(),
        [
            resolve(Label::ActivateAutoSplitter, lang),
            resolve(Label::AutoSplitterWebsite, lang)
        ]
    );

    owner.set(Appearance::Light);
    editor.auto_splitter.catalog.status = Some(Label::AutoSplitterUsingCached);
    editor.auto_splitter_edit().refresh_catalog(lang);
    assert!(actions.has_focus());
    assert_eq!(snapshot(&editor, &fonts), dark);
    editor.theme_changed();
    assert!(actions.focus_first());
    let light = snapshot(&editor, &fonts);

    assert_eq!(
        light
            .iter()
            .map(|(label, bounds, _)| (label, bounds))
            .collect::<Vec<_>>(),
        dark.iter()
            .map(|(label, bounds, _)| (label, bounds))
            .collect::<Vec<_>>()
    );

    for (old, new) in dark.iter().zip(&light) {
        assert_ne!(old.2, new.2);
    }

    editor.auto_splitter.catalog.status = None;
    editor.auto_splitter_edit().refresh_catalog(lang);
    assert!(actions.has_focus());
    assert_eq!(snapshot(&editor, &fonts), light);
    owner.set(Appearance::Dark);
    editor.auto_splitter.catalog.entry = None;
    editor.auto_splitter_edit().refresh_catalog(lang);
    let disabled = snapshot(&editor, &fonts);
    assert_eq!(disabled.len(), 1);
    let expected = Appearance::Dark.button_disabled_fill_color();

    assert_eq!(
        disabled[0].2,
        [expected.r(), expected.g(), expected.b(), expected.a()]
    );

    assert!(matches!(
        editor.auto_splitter.catalog.actions_state,
        Some(CatalogActions {
            enabled: false,
            website: None,
            ..
        })
    ));
    editor.auto_splitter.catalog.local_override.set(true);
    editor.auto_splitter_edit().refresh_catalog(lang);
    assert!(snapshot(&editor, &fonts).is_empty());
    let measure = actions
        .measure(&fonts, WIDTH as f32)
        .expect("empty catalog actions measure");

    assert_eq!(
        (measure.width, measure.height),
        (SPLITS_EDITOR_SIDE_BUTTON_WIDTH, 0.0)
    );

    editor.auto_splitter.catalog.local_override.set(false);
    editor.auto_splitter.catalog.entry = Some(entry());
    editor.auto_splitter_edit().refresh_catalog(lang);
    assert!(actions.focus_first());
    let restored = snapshot(&editor, &fonts);
    assert_eq!(restored, dark);
    let mut other = LiveAppearance::new(Appearance::Light);
    let mut independent = window_with_appearance(other.reader());
    independent.auto_splitter.catalog.entry = Some(entry());
    independent.auto_splitter_edit().refresh_catalog(lang);
    let mut independent_actions = Slot::new(independent.auto_splitter.catalog.actions.clone());
    assert!(independent_actions.focus_first());
    assert_eq!(snapshot(&independent, &fonts), light);
    drop(owner);
    other.set(Appearance::Dark);
    independent.theme_changed();
    assert!(independent_actions.focus_first());
    assert_eq!(snapshot(&independent, &fonts), dark);
    editor.theme_changed();
    assert!(actions.focus_first());
    assert_eq!(snapshot(&editor, &fonts), restored);
}

// Fit complete catalog diagnostics and local controls without a native surface.
const CONTENT_WIDTH: i32 = 800;
const CONTENT_HEIGHT: i32 = 700;
const PIXEL_BYTES: usize = 4;

fn layout_content(widget: &mut impl Widget<SplitsEditorAction>, fonts: &FontContext) {
    let measured = widget
        .measure(fonts, CONTENT_WIDTH as f32)
        .expect("catalog content measures on CPU");
    assert!(measured.height <= CONTENT_HEIGHT as f32);
    widget
        .layout(fonts, Rect::from_wh(CONTENT_WIDTH as f32, measured.height))
        .expect("catalog content lays out at its measured height");
}

fn draw_content(widget: &mut impl Widget<SplitsEditorAction>, fonts: &FontContext) -> Vec<u8> {
    let mut surface = surfaces::raster_n32_premul((CONTENT_WIDTH, CONTENT_HEIGHT))
        .expect("the bounded catalog content surface allocates");
    surface.canvas().clear(Color::TRANSPARENT);
    widget
        .draw(surface.canvas(), fonts, false)
        .expect("catalog content draws on CPU");
    let row_bytes = CONTENT_WIDTH as usize * PIXEL_BYTES;
    let mut pixels = vec![0; row_bytes * CONTENT_HEIGHT as usize];
    assert!(surface.canvas().read_pixels(
        &ImageInfo::new(
            (CONTENT_WIDTH, CONTENT_HEIGHT),
            ColorType::RGBA8888,
            AlphaType::Premul
        ),
        &mut pixels,
        row_bytes,
        (0, 0),
    ));
    pixels
}

fn content_tree(widget: &impl Widget<SplitsEditorAction>) -> AccessibilityTreeState {
    let mut builder = AccessibilityBuilder::new(
        "fixture",
        Rect::from_wh(CONTENT_WIDTH as f32, CONTENT_HEIGHT as f32),
    );

    let mut nodes = Vec::new();
    widget.append_accessibility(&mut builder, &mut Vec::new(), &mut nodes);
    builder.finish(nodes)
}

#[test]
fn catalog_content_captures_owner_text_toggle_and_retry_styles_at_refresh() {
    const DIAGNOSTIC: &str = "  module: <tag> 診断  ";
    let fonts = FontContext::new(FontMgr::new());

    for captured in [Appearance::Dark, Appearance::Light] {
        let opposite = if captured == Appearance::Dark {
            Appearance::Light
        } else {
            Appearance::Dark
        };

        let mut owner = LiveAppearance::new(captured);
        let independent = window_with_appearance(LiveAppearance::new(opposite).reader());
        let mut other_panel = independent.auto_splitter.catalog.build();
        layout_content(&mut other_panel, &fonts);
        let other_pixels = draw_content(&mut other_panel, &fonts);
        let mut editor = window_with_appearance(owner.reader());
        let lang = editor.language.get();

        // Expected content sequences are fixture data, independent of the
        // production conditional ordering. Descriptions/diagnostics stay authored.
        for (matched, error, labels, retry) in [
            (
                None,
                None,
                vec![resolve(Label::NoCompatibleAutoSplitters, lang)],
                false,
            ),
            (Some(entry()), None, vec!["fixture.description"], false),
            (
                None,
                Some(CatalogError::Diagnostic(DIAGNOSTIC.into())),
                vec![resolve(Label::AutoSplitterUsingCached, lang), DIAGNOSTIC],
                true,
            ),
        ] {
            owner.set(captured);
            editor.auto_splitter.catalog.lookup_done = true;
            editor.auto_splitter.catalog.entry = matched;
            editor.auto_splitter.catalog.error = error;
            editor.auto_splitter.catalog.status = retry.then_some(Label::AutoSplitterUsingCached);
            editor.auto_splitter_edit().refresh_catalog(lang);
            let mut panel = editor.auto_splitter.catalog.build();
            layout_content(&mut panel, &fonts);
            let retained = draw_content(&mut panel, &fonts);

            for appearance in [opposite, captured, opposite] {
                owner.set(appearance);
                // Publication alone must not restyle this mounted content.
                assert_eq!(draw_content(&mut panel, &fonts), retained);
                editor.auto_splitter_edit().refresh_catalog(lang);
                layout_content(&mut panel, &fonts);

                let mut reference = Column::new().spacing(12.0).push(
                    Toggle::new_with_style(
                        resolve(Label::UseLocalAutoSplitter, lang),
                        ToggleHandle::new(false),
                        captured.toggle_style(),
                    )
                    .with_style(appearance.toggle_style()),
                );

                for label in &labels {
                    reference =
                        reference.push(TextBlock::new(*label, appearance.body_text_style()));
                }

                if retry {
                    reference = reference.push(Button::with_style(
                        SplitsEditorCommand::AutoSplitter(
                            AutoSplitterCommand::LoadAutoSplitterCatalog,
                        )
                        .with_language(&editor.language),
                        appearance.dialog_button_style(),
                    ));
                }

                layout_content(&mut reference, &fonts);

                assert_eq!(
                    draw_content(&mut panel, &fonts),
                    draw_content(&mut reference, &fonts)
                );

                let geometry = |tree: AccessibilityTreeState| {
                    tree.into_parts()
                        .0
                        .nodes
                        .into_iter()
                        .map(|(_, node)| {
                            (node.role(), node.label().map(str::to_owned), node.bounds())
                        })
                        .collect::<Vec<_>>()
                };

                assert_eq!(
                    geometry(content_tree(&panel)),
                    geometry(content_tree(&reference))
                );

                assert_eq!(draw_content(&mut other_panel, &fonts), other_pixels);
                assert!(!editor.auto_splitter.catalog.local_override.get());

                assert!(
                    editor.auto_splitter.catalog.lookup.is_none()
                        && editor.auto_splitter.catalog.install.is_none()
                        && editor.auto_splitter.catalog.website.is_none()
                );

                // Restore the first capture before exercising another preview.
                owner.set(captured);
                editor.auto_splitter_edit().refresh_catalog(lang);
                layout_content(&mut panel, &fonts);
                assert_eq!(draw_content(&mut panel, &fonts), retained);
            }

            drop(panel);
        }

        let mut retained_panel = editor.auto_splitter.catalog.build();
        layout_content(&mut retained_panel, &fonts);
        let retained = draw_content(&mut retained_panel, &fonts);
        drop(owner);
        assert_eq!(draw_content(&mut retained_panel, &fonts), retained);
    }
}

fn local_reference(
    editor: &SplitsEditorWindow,
    captured: Appearance,
) -> (
    Row<SplitsEditorAction>,
    TextInputHandle<AutoSplitterSettingTextChrome>,
) {
    // The model's unchanged captured chrome is separate from the Open button.
    // Clone it into an independent controller so reference layout cannot reset
    // focus or text selection in the actual retained path model.
    let (chrome, text) = editor
        .auto_splitter
        .auto_splitter_path
        .with_field_mut(|field| (field.data.clone(), field.input.text().to_owned()));
    let input = TextInputHandle::new(chrome, text, false);
    (
        Row::new()
            .spacing(12.0)
            .vertical_align(VerticalAlign::Center)
            .push(
                Flexible::new(TextInput::new(
                    input.clone(),
                    &PopupCommandQueue::new().producer(),
                ))
                .grow(1.0)
                .shrink(1.0),
            )
            .push(
                Flexible::new(Button::with_style(
                    SplitsEditorCommand::AutoSplitter(AutoSplitterCommand::ChooseAutoSplitter)
                        .with_language(&editor.language),
                    captured.dialog_button_style(),
                ))
                .shrink(0.0),
            ),
        input,
    )
}

#[test]
fn catalog_local_open_keeps_focus_and_draft_across_preference_replacement() {
    let fonts = FontContext::new(FontMgr::new());
    let mut owner = LiveAppearance::new(Appearance::Dark);
    let mut editor = window_with_appearance(owner.reader());
    editor.auto_splitter.catalog.local_override.set(true);
    editor
        .auto_splitter
        .auto_splitter_settings
        .active_runtime_path = Some("fixture.wasm".into());
    {
        let lang = editor.language.get();
        editor.auto_splitter_edit().refresh_catalog(lang)
    };

    let mut panel = editor.auto_splitter.catalog.build();
    layout_content(&mut panel, &fonts);
    let (tree, _) = content_tree(&panel).into_parts();
    assert!(
        !tree
            .nodes
            .iter()
            .any(|(_, node)| node.role() == Role::Label)
    );

    // Unicode fallback can enlarge the input's intrinsic height. Seed the same
    // draft before either row is measured so both layouts see equivalent text.
    // Publication/status checks below draw without layout or pointer refresh.
    editor
        .auto_splitter
        .auto_splitter_path
        .with_field_mut(|field| {
            field.input.select_all();
            field.input.insert_text("é🔒中");
        });
    let mut controls = Slot::new(editor.auto_splitter.catalog.local_controls.clone());
    layout_content(&mut controls, &fonts);
    assert!(controls.focus_first());
    editor
        .auto_splitter
        .auto_splitter_path
        .with_field_mut(|field| field.input.set_selection(2, 6));
    let focus = controls.focused_rect();
    let mut button_capture = Appearance::Dark;

    for appearance in [Appearance::Light, Appearance::Dark, Appearance::Light] {
        let retained = draw_content(&mut controls, &fonts);
        let focused = content_tree(&controls).into_parts().0.focus;
        let frame = controls.frame_request();
        owner.set(appearance);
        editor.auto_splitter.catalog.status = Some(Label::AutoSplitterUsingCached);
        editor.auto_splitter.catalog.error =
            Some(CatalogError::Diagnostic("module.diagnostic".into()));
        {
            let lang = editor.language.get();
            editor.auto_splitter_edit().refresh_catalog(lang)
        };

        assert_eq!(draw_content(&mut controls, &fonts), retained);
        assert_eq!(content_tree(&controls).into_parts().0.focus, focused);
        assert_eq!(controls.focused_rect(), focus);
        assert_eq!(controls.frame_request(), frame);
        editor
            .auto_splitter
            .auto_splitter_path
            .with_field_mut(|field| assert_eq!(field.input.selected_text().as_deref(), Some("🔒")));
        let (mut reference, reference_input) = local_reference(&editor, button_capture);
        layout_content(&mut reference, &fonts);
        assert!(reference.focus_first());
        reference_input.with_field_mut(|field| field.input.set_selection(2, 6));

        assert!(
            draw_content(&mut controls, &fonts) == draw_content(&mut reference, &fonts),
            "actual bounds: {:?}; reference bounds: {:?}",
            content_tree(&controls)
                .into_parts()
                .0
                .nodes
                .iter()
                .filter_map(|(_, node)| node.bounds())
                .collect::<Vec<_>>(),
            content_tree(&reference)
                .into_parts()
                .0
                .nodes
                .iter()
                .filter_map(|(_, node)| node.bounds())
                .collect::<Vec<_>>(),
        );

        // Replacing surrounding chrome must reuse the input controller. Do not
        // refocus it here: that would blur/validate the live draft first and
        // would hide a regression in retained focus or Unicode selection.
        editor.theme_changed();
        button_capture = appearance;
        layout_content(&mut controls, &fonts);
        assert!(controls.has_focus());
        editor
            .auto_splitter
            .auto_splitter_path
            .with_field_mut(|field| assert_eq!(field.input.selected_text().as_deref(), Some("🔒")));
        let (mut reference, reference_input) = local_reference(&editor, button_capture);
        layout_content(&mut reference, &fonts);
        assert!(reference.focus_first());
        reference_input.with_field_mut(|field| field.input.set_selection(2, 6));
        assert!(draw_content(&mut controls, &fonts) == draw_content(&mut reference, &fonts));
        assert_eq!(controls.focused_rect(), focus);
        editor
            .auto_splitter
            .auto_splitter_path
            .with_field_mut(|field| {
                assert_eq!(
                    field.data.style.colors.fill,
                    appearance.text_input_style(FONT_SIZE_CONTROL).colors.fill
                );

                // The model's undo history belongs to the portable editing engine; macOS
                // edits text natively (`livesplit_gui::text_input::NATIVE_EDITING`).
                #[cfg(not(target_os = "macos"))]
                {
                    assert!(field.input.undo());
                    assert_eq!(field.input.text(), "");
                    assert!(field.input.redo());
                }
                field.input.set_selection(2, 6);
            });
    }

    let (tree, paths) = content_tree(&controls).into_parts();
    let action = SplitsEditorCommand::AutoSplitter(AutoSplitterCommand::ChooseAutoSplitter)
        .with_language(&editor.language);
    let (id, _) = tree
        .nodes
        .iter()
        .find(|(_, node)| node.role() == Role::Button && node.label() == Some(action.label()))
        .expect("the local chooser retains its localized accessible button");

    let update = controls.handle_accessibility_action(
        &paths[id],
        &ActionRequest {
            action: accesskit::Action::Click,
            target_tree: TreeId::ROOT,
            target_node: *id,
            data: None,
        },
    );

    assert!(
        update.message.map(|action| action.command)
            == Some(SplitsEditorCommand::AutoSplitter(
                AutoSplitterCommand::ChooseAutoSplitter
            ))
    );

    let retained = draw_content(&mut controls, &fonts);
    drop(owner);
    assert_eq!(draw_content(&mut controls, &fonts), retained);
    assert!(
        editor.auto_splitter.catalog.active && editor.auto_splitter.catalog.local_override.get()
    );

    assert!(
        editor.auto_splitter.catalog.lookup.is_none()
            && editor.auto_splitter.catalog.install.is_none()
            && editor.auto_splitter.catalog.website.is_none()
    );
}
