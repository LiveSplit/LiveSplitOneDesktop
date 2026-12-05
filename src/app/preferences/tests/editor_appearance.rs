//! Application-owned editor shell inputs at construction and refresh boundaries.
//!
//! CPU fixtures retain real control trees without native windows, configuration
//! I/O, clipboard actions or global preference publication. Inner row styles and
//! native chrome have separate contracts; these tests cover shell capture/refresh,
//! action identity and focus without changing their lifecycle policies.

use crate::{
    app::preferences::tests::{
        dialog_appearance::{HEIGHT, WIDTH, paint},
        *,
    },
    localization::{Label, LanguageHandle, resolve},
    storage::config::SettingsPreferences,
    ui::{
        commands::{
            AuxiliaryWindow, LayoutEditorWindowCommand, MainWindowCommand, SettingsWindowCommand,
        },
        editor_controls::EditorControls,
        windows::{LayoutEditorWindow, WindowContent, WindowWidget},
    },
};
use livesplit_core::{Run, Segment, Timer};
use livesplit_gui::{
    FontContext, WindowPresentation,
    accesskit::{Action, ActionRequest, Role, TreeId},
    dpi::LogicalSize,
    graphics::text::FontMgr,
    theme::{Appearance, AppearanceHandle, LiveAppearance},
    widgets::Update,
};

// The timer layout needs an initial size even though these tests never render
// the timer. Match the existing layout-editor fixture's logical dimensions.
const TIMER_SIZE: LogicalSize<f64> = LogicalSize::new(300.0, 500.0);
// The shared paint fixture returns packed RGBA pixels without row padding.
const PIXEL_BYTES: usize = 4;

fn open_settings(app: &mut LiveSplitOne) {
    app.apply_update(Update::with_message(MainWindowCommand::OpenWindow(
        AuxiliaryWindow::Settings,
    )));
}

#[test]
fn settings_shell_samples_its_application_on_rebuild_without_changing_saved_selection() {
    let fonts = FontContext::new(FontMgr::new());

    let saved_config = || Config::with_ui_preferences(None, ThemePreference::Dark);

    let saved: Config = saved_config();
    let mut first = application(saved_config());
    let mut other = application(saved_config());
    first
        .ui_state
        .set_preferences(Some(Lang::English), ThemePreference::Light);
    open_settings(&mut first);
    open_settings(&mut other);
    let settings = first.settings_window.as_mut().expect("Settings opened");
    let light = paint(settings, &fonts, Appearance::Light);

    // Paint uses the live preview, while the control's opening selection comes
    // from saved config. Invoking the button returns a command without applying it.
    let (tree, paths) = settings
        .accessibility_tree("fixture", &fonts, WIDTH as f32, HEIGHT as f32)
        .expect("the in-memory Settings tree lays out")
        .into_parts();
    let confirm = tree
        .nodes
        .iter()
        .find(|(_, node)| {
            node.role() == Role::Button && node.label() == Some(resolve(Label::Ok, Lang::English))
        })
        .expect("Settings contains its confirm button")
        .0;
    assert!(matches!(
        settings
            .handle_accessibility_action(
                &paths[&confirm],
                &ActionRequest {
                    action: Action::Click,
                    target_tree: TreeId::ROOT,
                    target_node: confirm,
                    data: None,
                }
            )
            .message,
        Some(SettingsWindowCommand::ApplySettings(SettingsPreferences {
            theme: ThemePreference::Dark,
            ..
        }))
    ));

    let independent = paint(
        other
            .settings_window
            .as_mut()
            .expect("independent Settings opened"),
        &fonts,
        Appearance::Dark,
    );

    first.ui_state.restore_from_config(&saved);
    let settings = first
        .settings_window
        .as_mut()
        .expect("Settings remains open");
    // Publication alone does not rebuild cached widgets or schedule new frames.
    assert_eq!(paint(settings, &fonts, Appearance::Light), light);
    settings.theme_changed();
    assert_eq!(paint(settings, &fonts, Appearance::Dark), independent);
    first
        .ui_state
        .set_preferences(Some(Lang::English), ThemePreference::Light);
    let settings = first
        .settings_window
        .as_mut()
        .expect("Settings remains open");
    settings.theme_changed();
    assert_eq!(paint(settings, &fonts, Appearance::Light), light);

    assert_eq!(
        paint(
            other
                .settings_window
                .as_mut()
                .expect("independent Settings remains open"),
            &fonts,
            Appearance::Dark
        ),
        independent
    );

    let mut retained = first.settings_window.take().expect("Settings remains open");
    drop(first);
    retained.theme_changed();
    paint(&mut retained, &fonts, Appearance::Light);
    drop(retained);
    other
        .ui_state
        .set_preferences(Some(Lang::English), ThemePreference::Light);
    // Reopening starts from the owner's latest paint input while keeping saved
    // preference policy. Closing here drops only CPU content, not native windows.
    other.settings_window = None;
    open_settings(&mut other);

    paint(
        other.settings_window.as_mut().expect("Settings reopened"),
        &fonts,
        Appearance::Light,
    );
}

#[track_caller]
fn layout_editor(
    language: LanguageHandle,
    appearance: Appearance,
    fonts: &FontContext,
) -> LayoutEditorWindow {
    // Snapshot fixtures keep their fixed paint input while application
    // preferences change. Live icon publication is exercised separately below.
    layout_editor_with_reader(language, LiveAppearance::new(appearance).reader(), fonts)
}

#[track_caller]
fn layout_editor_with_reader(
    language: LanguageHandle,
    appearance: AppearanceHandle,
    fonts: &FontContext,
) -> LayoutEditorWindow {
    let mut run = Run::new();
    run.push_segment(Segment::new("fixture.segment"));
    let timer = Timer::new(run)
        .expect("the fixture contains a valid segment")
        .into_shared();
    LayoutEditorWindow::new(
        SharedLayout::new(Layout::default_layout(Lang::English), TIMER_SIZE),
        timer,
        Some(fonts.clone()),
        language,
        appearance,
        &EditorControls::for_tests(),
    )
}

#[test]
fn layout_editor_with_an_independent_palette_keeps_its_colors_and_focus() {
    let fonts = FontContext::new(FontMgr::new());
    let mut first = application(Config::default());
    let mut other = application(Config::default());
    other
        .ui_state
        .set_preferences(Some(Lang::English), ThemePreference::Light);

    let mut editor = layout_editor(
        first.ui_state.language.reader(),
        first.ui_state.appearance.get(),
        &fonts,
    );

    let mut independent = layout_editor(
        other.ui_state.language.reader(),
        other.ui_state.appearance.get(),
        &fonts,
    );

    let (initial, paths) = editor
        .accessibility_tree("fixture", &fonts, WIDTH as f32, HEIGHT as f32)
        .expect("the layout editor tree lays out")
        .into_parts();
    let cancel = initial
        .nodes
        .iter()
        .find(|(_, node)| {
            node.role() == Role::Button
                && node.label() == Some(resolve(Label::Cancel, Lang::English))
        })
        .expect("the editor contains its cancel button")
        .0;

    let request = |action| ActionRequest {
        action,
        target_tree: TreeId::ROOT,
        target_node: cancel,
        data: None,
    };

    editor.handle_accessibility_action(&paths[&cancel], &request(Action::Focus));
    let captured = paint(&mut editor, &fonts, Appearance::Dark);
    let light = paint(&mut independent, &fonts, Appearance::Light);
    first
        .ui_state
        .set_preferences(Some(Lang::English), ThemePreference::Light);
    editor.theme_changed();
    assert_eq!(paint(&mut editor, &fonts, Appearance::Dark), captured);
    let (current, current_paths) = editor
        .accessibility_tree("fixture", &fonts, WIDTH as f32, HEIGHT as f32)
        .expect("the retained tree lays out")
        .into_parts();
    assert_eq!(current.focus, cancel);
    assert_eq!(current_paths[&cancel], paths[&cancel]);
    assert!(matches!(
        editor
            .handle_accessibility_action(&current_paths[&cancel], &request(Action::Click))
            .message,
        Some(LayoutEditorWindowCommand::Close { apply: false })
    ));

    let mut fresh = layout_editor(
        first.ui_state.language.reader(),
        first.ui_state.appearance.get(),
        &fonts,
    );

    paint(&mut fresh, &fonts, Appearance::Light);
    first.ui_state.restore_from_config(&Config::default());
    fresh.theme_changed();
    paint(&mut fresh, &fonts, Appearance::Light);
    assert_eq!(paint(&mut independent, &fonts, Appearance::Light), light);
}

#[test]
fn layout_editor_refresh_matches_a_fresh_editor_and_preserves_focus() {
    let fonts = FontContext::new(FontMgr::new());
    let mut app = application(Config::default());
    let mut other = application(Config::default());
    other
        .ui_state
        .set_preferences(Some(Lang::English), ThemePreference::Light);

    let mut editor = layout_editor_with_reader(
        app.ui_state.language.reader(),
        app.ui_state.appearance.reader(),
        &fonts,
    );

    let mut independent = layout_editor_with_reader(
        other.ui_state.language.reader(),
        other.ui_state.appearance.reader(),
        &fonts,
    );

    let (tree, paths) = editor
        .accessibility_tree("fixture", &fonts, WIDTH as f32, HEIGHT as f32)
        .expect("the editor tree lays out")
        .into_parts();
    let icons: Vec<_> = [
        Label::AddComponent,
        Label::RemoveComponent,
        Label::DuplicateComponent,
        Label::MoveComponentUp,
        Label::MoveComponentDown,
    ]
    .map(|label| {
        tree.nodes
            .iter()
            .find(|(_, node)| {
                node.role() == Role::Button && node.label() == Some(resolve(label, Lang::English))
            })
            .expect("the rail exposes every action button")
            .1
            .bounds()
            .expect("action buttons have bounds")
    })
    .into_iter()
    .collect();
    // Font buttons now preview the retained setting in both modes. Their
    // entire surface follows the live appearance, including in default mode.
    let font_buttons: Vec<_> = tree
        .nodes
        .iter()
        .filter(|(_, node)| {
            node.role() == Role::Button
                && node.value() == Some(resolve(Label::DefaultFont, Lang::English))
        })
        .map(|(_, node)| node.bounds().expect("font preview buttons have bounds"))
        .collect();
    assert!(!font_buttons.is_empty());
    let cancel = tree
        .nodes
        .iter()
        .find(|(_, node)| {
            node.role() == Role::Button
                && node.label() == Some(resolve(Label::Cancel, Lang::English))
        })
        .expect("the retained footer contains Cancel")
        .0;

    let request = |action| ActionRequest {
        action,
        target_tree: TreeId::ROOT,
        target_node: cancel,
        data: None,
    };

    editor.handle_accessibility_action(&paths[&cancel], &request(Action::Focus));
    let captured = paint(&mut editor, &fonts, Appearance::Dark);
    independent.handle_accessibility_action(&paths[&cancel], &request(Action::Focus));
    let independent_pixels = paint(&mut independent, &fonts, Appearance::Light);
    app.ui_state
        .set_preferences(Some(Lang::English), ThemePreference::Light);
    let preview = paint(&mut editor, &fonts, Appearance::Dark);
    assert_ne!(preview, captured);

    for (index, (old, new)) in captured
        .as_chunks::<PIXEL_BYTES>()
        .0
        .iter()
        .zip(preview.as_chunks::<PIXEL_BYTES>().0)
        .enumerate()
    {
        if old != new {
            let x = (index % WIDTH as usize) as f64;
            let y = (index / WIDTH as usize) as f64;

            assert!(
                icons
                    .iter()
                    .chain(&font_buttons)
                    .any(|rect| x >= rect.x0 && x < rect.x1 && y >= rect.y0 && y < rect.y1),
                "cached controls outside live buttons must retain their paint at ({x}, {y})"
            );
        }
    }

    // Corners lie outside the centered vector. Even each button's own chrome
    // retains its snapshot while the decorative content follows the live reader.
    const CHROME_INSET: f64 = 2.0;

    for rect in &icons {
        let offset = (((rect.y0 + CHROME_INSET) as usize * WIDTH as usize)
            + (rect.x0 + CHROME_INSET) as usize)
            * PIXEL_BYTES;

        assert_eq!(
            &captured[offset..offset + PIXEL_BYTES],
            &preview[offset..offset + PIXEL_BYTES]
        );
    }

    // Compare every control within the settings panel across the refresh.
    // The accessible parent describes membership independently of layout wrappers.
    let (_, panel) = tree
        .nodes
        .iter()
        .find(|(_, node)| node.role() == Role::TabPanel)
        .expect("the editor exposes its active settings panel");
    let mut pending = panel.children().to_vec();
    let mut settings_bounds = Vec::new();
    while let Some(id) = pending.pop() {
        let (_, node) = tree
            .nodes
            .iter()
            .find(|(child, _)| *child == id)
            .expect("a full tree includes every referenced child");
        pending.extend_from_slice(node.children());
        if let Some(bounds) = node.bounds() {
            settings_bounds.push((id, bounds));
        }
    }

    assert!(
        !settings_bounds.is_empty(),
        "the real tree exposes its settings children"
    );

    editor.theme_changed();
    // Compare the entire first frame, including the rail, list, tabs and
    // footer, against a fresh editor with the same selection and focus.
    assert!(paint(&mut editor, &fonts, Appearance::Light) == independent_pixels);

    let (current, current_paths) = editor
        .accessibility_tree("fixture", &fonts, WIDTH as f32, HEIGHT as f32)
        .expect("the retained tree lays out")
        .into_parts();

    for (id, bounds) in settings_bounds {
        assert_eq!(
            current
                .nodes
                .iter()
                .find(|(current_id, _)| *current_id == id)
                .and_then(|(_, node)| node.bounds()),
            Some(bounds)
        );
    }

    assert_eq!(current.focus, cancel);
    assert_eq!(current_paths[&cancel], paths[&cancel]);
    assert!(matches!(
        editor
            .handle_accessibility_action(&current_paths[&cancel], &request(Action::Click))
            .message,
        Some(LayoutEditorWindowCommand::Close { apply: false })
    ));
    app.ui_state.restore_from_config(&Config::default());
    // The normal refresh restores both shell and row styles and footer focus.
    assert!(paint(&mut editor, &fonts, Appearance::Light) != captured);
    editor.theme_changed();
    assert_eq!(paint(&mut editor, &fonts, Appearance::Dark), captured);

    assert_eq!(
        paint(&mut independent, &fonts, Appearance::Light),
        independent_pixels
    );

    drop(app);
    assert_eq!(paint(&mut editor, &fonts, Appearance::Dark), captured);
}
