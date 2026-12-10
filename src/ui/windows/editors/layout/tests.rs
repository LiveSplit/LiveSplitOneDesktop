//! Windowless language and command coverage for the real layout-editor tree.
//!
//! Fixtures own their layouts, timers, fonts and language publishers. Native
//! windows, persistence, popup effects and global preference publication stay out
//! of these tests; refreshes follow the application's existing callback contract.

use crate::{
    localization::{Label, LiveLanguage, SUPPORTED_LANGUAGES, resolve},
    ui::{
        commands::LayoutEditorWindowCommand,
        editor_controls::EditorControls,
        settings_table::ImageSelectButtonHandle,
        windows::{WindowContent, WindowWidget, editors::layout::*},
    },
};
use livesplit_core::{Lang, Layout, LayoutEditor, Run, Segment, Timer};
use livesplit_gui::{
    WindowPresentation,
    accesskit::{Action, ActionRequest, Role, TreeId},
    dpi::LogicalSize,
    graphics::text::FontMgr,
    input::{Key, KeyEvent, ModifiersState, NamedKey},
    theme::{Appearance, LiveAppearance, Motion},
    widgets::{Event, Widget},
};

#[track_caller]
pub fn window(language: &LiveLanguage, fonts: &FontContext) -> LayoutEditorWindow {
    window_with_appearance(language, fonts, Appearance::Dark)
}

#[track_caller]
fn window_with_appearance(
    language: &LiveLanguage,
    fonts: &FontContext,
    appearance: Appearance,
) -> LayoutEditorWindow {
    let mut run = Run::new();
    run.push_segment(Segment::new("fixture.segment"));
    let timer = Timer::new(run)
        .expect("the fixture contains a valid segment")
        .into_shared();
    LayoutEditorWindow::new(
        SharedLayout::new(
            Layout::default_layout(Lang::English),
            LogicalSize::new(300.0, 500.0),
        ),
        timer,
        Some(fonts.clone()),
        language.reader(),
        LiveAppearance::new(appearance).reader(),
        &EditorControls::for_tests(),
    )
}

#[test]
fn layout_editor_scrolls_from_opening_state_and_fixed_footer() {
    let fonts = FontContext::new(FontMgr::new());
    let language = LiveLanguage::new(Lang::English);
    let mut editor = window_with_appearance(
        &language,
        &fonts,
        Appearance::Dark.with_motion(Motion::Reduced),
    );
    // At the minimum supported height the component list is taller than the
    // viewport. Its position measures actual movement through the window entry point.
    let snapshot = |editor: &mut LayoutEditorWindow| {
        let (tree, paths) = editor
            .accessibility_tree("fixture", &fonts, 500.0, 325.0)
            .unwrap()
            .into_parts();
        let top = tree
            .nodes
            .iter()
            .find(|(_, n)| n.role() == Role::ListBox)
            .unwrap()
            .1
            .bounds()
            .unwrap()
            .y0;
        (top, tree, paths)
    };
    let (top, initial, paths) = snapshot(&mut editor);
    let space = KeyEvent::press_for_tests(Key::Character(" ".into()));
    assert!(
        editor
            .handle_event(Event::KeyboardInput(&space))
            .key_handled
    );
    let (paged, current, _) = snapshot(&mut editor);
    assert!(paged < top);
    assert_eq!(current.focus, initial.focus);
    editor.handle_event(Event::ModifiersChanged(ModifiersState::SHIFT));
    assert!(
        editor
            .handle_event(Event::KeyboardInput(&space))
            .key_handled
    );
    assert_eq!(snapshot(&mut editor).0, top);
    editor.handle_event(Event::ModifiersChanged(ModifiersState::empty()));

    let cancel = initial
        .nodes
        .iter()
        .find(|(_, n)| {
            n.role() == Role::Button && n.label() == Some(resolve(Label::Cancel, language.get()))
        })
        .unwrap()
        .0;
    editor.handle_accessibility_action(
        &paths[&cancel],
        &ActionRequest {
            action: Action::Focus,
            target_tree: TreeId::ROOT,
            target_node: cancel,
            data: None,
        },
    );
    let down = KeyEvent::press_for_tests(NamedKey::ArrowDown);
    assert!(editor.handle_event(Event::KeyboardInput(&down)).key_handled);
    let (scrolled, current, _) = snapshot(&mut editor);
    assert!(scrolled < top && scrolled > paged);
    assert_eq!(current.focus, cancel);
}

#[test]
fn component_list_focus_survives_restyling() {
    let fonts = FontContext::new(FontMgr::new());
    let language = LiveLanguage::new(Lang::English);
    let mut editor = window(&language, &fonts);
    let tree = |editor: &mut LayoutEditorWindow| {
        editor
            .accessibility_tree("fixture", &fonts, 500.0, 700.0)
            .unwrap()
            .into_parts()
    };
    let (before, paths) = tree(&mut editor);
    let (id, _) = before
        .nodes
        .iter()
        .find(|(_, node)| node.role() == Role::ListBoxOption && node.is_selected() == Some(true))
        .unwrap();
    editor.handle_accessibility_action(
        &paths[id],
        &ActionRequest {
            action: Action::Focus,
            target_tree: TreeId::ROOT,
            target_node: *id,
            data: None,
        },
    );
    editor.theme_changed();
    assert_eq!(tree(&mut editor).0.focus, *id);
}

#[test]
fn both_settings_tabs_expose_their_panel_inside_the_main_landmark() {
    let lang = Lang::English;
    let fonts = FontContext::new(FontMgr::new());
    let language = LiveLanguage::new(lang);
    let mut editor = window(&language, &fonts);
    let snapshot = |editor: &mut LayoutEditorWindow| {
        editor
            .accessibility_tree("fixture", &fonts, 600.0, 850.0)
            .unwrap()
            .into_parts()
    };
    for label in [Label::Component, Label::Layout] {
        let (tree, paths) = snapshot(&mut editor);
        let (tab, _) = tree
            .nodes
            .iter()
            .find(|(_, n)| n.role() == Role::Tab && n.label() == Some(resolve(label, lang)))
            .unwrap();
        editor.handle_accessibility_action(
            &paths[tab],
            &ActionRequest {
                action: Action::Focus,
                target_tree: TreeId::ROOT,
                target_node: *tab,
                data: None,
            },
        );
        let (current, _) = snapshot(&mut editor);
        assert_eq!(current.focus, *tab);
        let (_, main) = current
            .nodes
            .iter()
            .find(|(_, n)| n.role() == Role::Main)
            .unwrap();
        let (_, actions) = current
            .nodes
            .iter()
            .find(|(_, n)| {
                n.role() == Role::Region && n.label() == Some(resolve(Label::EditorActions, lang))
            })
            .unwrap();
        let (panel, content) = current
            .nodes
            .iter()
            .find(|(id, n)| main.children().contains(id) && n.role() == Role::TabPanel)
            .unwrap();
        assert_eq!(content.labelled_by(), &[*tab]);
        assert!(!content.children().is_empty());
        let (_, selected) = current.nodes.iter().find(|(id, _)| id == tab).unwrap();
        assert_eq!(selected.controls(), &[*panel]);
        assert_eq!(selected.is_selected(), Some(true));
        assert!(
            current
                .nodes
                .iter()
                .any(|(id, n)| main.children().contains(id)
                    && n.role() == Role::ListBox
                    && n.label() == Some(resolve(Label::Component, lang)))
        );
        for label in [
            Label::AddComponent,
            Label::RemoveComponent,
            Label::DuplicateComponent,
            Label::MoveComponentUp,
            Label::MoveComponentDown,
        ] {
            assert!(
                current
                    .nodes
                    .iter()
                    .any(|(id, n)| actions.children().contains(id)
                        && n.label() == Some(resolve(label, lang)))
            );
        }
    }
}

#[test]
fn tab_colors_capture_the_owner_and_retain_keyboard_selection_and_focus() {
    use crate::ui::editor_controls::tests::{assert_tab_paint, focus_tabs};
    use livesplit_gui::{theme::LiveAppearance, widgets::Update};
    let fonts = FontContext::new(FontMgr::new());
    let language = LiveLanguage::new(Lang::English);
    let mut appearance = LiveAppearance::new(Appearance::Dark);
    let mut editor = window_with_appearance(&language, &fonts, appearance.get());
    focus_tabs(&mut editor.root, &editor.settings_tab, &fonts);
    editor.apply_non_action_update(Update::none(), true);

    let captured = assert_tab_paint(
        &mut editor.root,
        &editor.settings_tab,
        &fonts,
        Appearance::Dark,
    );

    appearance.set(Appearance::Light);
    editor.theme_changed();
    assert_eq!(editor.settings_tab.selected(), 1);

    assert_eq!(
        assert_tab_paint(
            &mut editor.root,
            &editor.settings_tab,
            &fonts,
            Appearance::Dark
        ),
        captured
    );

    let mut fresh = window_with_appearance(&language, &fonts, appearance.get());
    focus_tabs(&mut fresh.root, &fresh.settings_tab, &fonts);
    fresh.apply_non_action_update(Update::none(), true);

    let light = assert_tab_paint(
        &mut fresh.root,
        &fresh.settings_tab,
        &fonts,
        Appearance::Light,
    );

    assert_eq!(captured.0, light.0);
    assert_ne!(captured.1, light.1);
    appearance.set(Appearance::Dark);
    fresh.theme_changed();
    assert_eq!(fresh.settings_tab.selected(), 1);

    assert_eq!(
        assert_tab_paint(
            &mut fresh.root,
            &fresh.settings_tab,
            &fonts,
            Appearance::Light
        ),
        light
    );

    assert_eq!(
        assert_tab_paint(
            &mut editor.root,
            &editor.settings_tab,
            &fonts,
            Appearance::Dark
        ),
        captured
    );
}

#[test]
fn editor_text_and_shell_actions_follow_live_language_without_replacing_focus() {
    let fonts = FontContext::new(FontMgr::new());
    let mut language = LiveLanguage::new(Lang::English);
    let mut editor = window(&language, &fonts);
    // Use production default dimensions without creating a native surface.
    let initial = editor
        .accessibility_tree("fixture", &fonts, 500.0, 700.0)
        .expect("the editor lays out using embedded fonts")
        .into_parts();
    let focused = initial
        .0
        .nodes
        .iter()
        .find(|(_, node)| {
            node.role() == Role::Button
                && node.label() == Some(resolve(Label::Cancel, Lang::English))
        })
        .expect("the editor has a cancel button")
        .0;

    editor.handle_accessibility_action(
        &initial.1[&focused],
        &ActionRequest {
            action: Action::Focus,
            target_tree: TreeId::ROOT,
            target_node: focused,
            data: None,
        },
    );

    let independent_language = LiveLanguage::new(Lang::Japanese);
    let independent = window(&independent_language, &fonts);

    for &lang in SUPPORTED_LANGUAGES {
        language.set(lang);
        editor.theme_changed();

        assert_eq!(
            editor.definition(None).title,
            resolve(Label::LayoutEditorTitle, lang)
        );

        assert_eq!(
            editor.settings_tab.items(),
            [
                resolve(Label::Layout, lang),
                resolve(Label::Component, lang)
            ]
        );

        let state = editor.editor_state();
        let oracle = LayoutEditor::new(Layout::default_layout(Lang::English))
            .expect("the default layout is non-empty");
        let expected = oracle.state(&mut ImageCache::new(), lang);
        assert_eq!(state.components, expected.components);
        let (tree, paths) = editor
            .accessibility_tree("fixture", &fonts, 500.0, 700.0)
            .expect("the editor lays out using embedded fonts")
            .into_parts();
        assert_eq!(tree.focus, focused);
        assert_eq!(paths[&focused], initial.1[&focused]);

        for label in [
            Label::AddComponent,
            Label::RemoveComponent,
            Label::DuplicateComponent,
            Label::MoveComponentUp,
            Label::MoveComponentDown,
            Label::Ok,
            Label::Cancel,
        ] {
            assert!(
                tree.nodes
                    .iter()
                    .any(|(_, node)| node.label() == Some(resolve(label, lang)))
            );
        }

        for field in &expected.general_settings.fields {
            assert!(
                tree.nodes.iter().any(|(_, node)| node.role() == Role::Label
                    && node.value() == Some(field.text.as_ref()))
            );
        }

        for (label, apply) in [(Label::Ok, true), (Label::Cancel, false)] {
            let id = tree
                .nodes
                .iter()
                .find(|(_, node)| {
                    node.role() == Role::Button && node.label() == Some(resolve(label, lang))
                })
                .expect("the translated footer button retains its action")
                .0;

            let update = editor.handle_accessibility_action(
                &paths[&id],
                &ActionRequest {
                    action: Action::Click,
                    target_tree: TreeId::ROOT,
                    target_node: id,
                    data: None,
                },
            );

            assert!(matches!(
                update.message,
                Some(LayoutEditorWindowCommand::Close { apply: actual }) if actual == apply
            ));
        }

        assert_eq!(
            independent.definition(None).title,
            resolve(Label::LayoutEditorTitle, Lang::Japanese)
        );
    }

    language.set(Lang::English);
    editor.theme_changed();

    assert_eq!(
        editor.settings_tab.items(),
        [
            resolve(Label::Layout, Lang::English),
            resolve(Label::Component, Lang::English)
        ]
    );
}

#[test]
fn command_payloads_and_component_selection_survive_language_refresh() {
    let fonts = FontContext::new(FontMgr::new());
    let mut language = LiveLanguage::new(Lang::English);
    let mut editor = window(&language, &fonts);
    let count = editor.editor_state().components.len();
    let duplicate =
        LayoutEditorAction::new(LayoutEditorCommand::DuplicateComponent, language.reader());
    editor.handle_action(duplicate);
    assert_eq!(editor.editor_state().components.len(), count + 1);
    let selected = editor.editor_state().selected_component;

    for &lang in SUPPORTED_LANGUAGES {
        language.set(lang);
        editor.theme_changed();
        let state = editor.editor_state();
        assert_eq!(state.selected_component, selected);
        assert_eq!(editor.component_list.selected(), Some(selected as usize));
        let target = 0;
        editor.handle_action(LayoutEditorAction::new(
            LayoutEditorCommand::MoveComponentTo(target),
            language.reader(),
        ));
        assert_eq!(editor.editor_state().selected_component, target as u32);
        editor.handle_action(LayoutEditorAction::new(
            LayoutEditorCommand::MoveComponentTo(selected as usize),
            language.reader(),
        ));
    }
}

/// The handle of the image row the editor's settings show now.
#[track_caller]
fn shown_image(editor: &LayoutEditorWindow) -> ImageSelectButtonHandle {
    editor
        .shown_image()
        .expect("the layout settings have a background image row")
}

#[test]
fn the_background_value_cell_accepts_files_and_its_name_cell_does_not() {
    use livesplit_core::settings::Value;
    use livesplit_gui::{FileDrop, graphics::Point, widgets::Event};
    use std::{cell::Cell, path::Path};

    let fonts = FontContext::new(FontMgr::new());
    let mut editor = window(&LiveLanguage::new(Lang::English), &fonts);
    let state = editor.editor_state();
    let label = state
        .general_settings
        .fields
        .iter()
        .find(|f| matches!(f.value, Value::LayoutBackground(_)))
        .unwrap()
        .text
        .as_ref();
    let (tree, _) = editor
        .accessibility_tree("fixture", &fonts, 900.0, 850.0)
        .unwrap()
        .into_parts();
    let path = Path::new("background.webp");
    for (is_swatch, release) in [(false, false), (true, false), (true, true)] {
        let bounds = tree
            .nodes
            .iter()
            .find(|(_, node)| {
                if is_swatch {
                    matches!(node.role(), Role::ColorWell | Role::Button)
                        && node.label() == Some(label)
                } else {
                    node.role() == Role::Label && node.value() == Some(label)
                }
            })
            .expect("the layout background exposes its caption and its swatch")
            .1
            .bounds()
            .unwrap();
        let position = Point::new(
            (bounds.x0 + bounds.width() / 2.0) as f32,
            (bounds.y0 + bounds.height() / 2.0) as f32,
        );
        let target = Cell::new(None);
        let update = WindowWidget::handle_event(
            &mut editor,
            Event::FileDrop(FileDrop::new(position, path, release, &target)),
        );
        assert_eq!(target.get().is_some(), is_swatch);
        if release {
            assert!(matches!(
                update.message,
                Some(LayoutEditorWindowCommand::ChooseImage(row, Some(dropped)))
                    if dropped == path && editor.image_control(row).is_some()
            ));
        } else {
            assert!(update.message.is_none());
        }
    }
}

#[test]
fn image_chooser_request_survives_selection_rebuilding_and_does_not_replace_the_next_action() {
    let fonts = FontContext::new(FontMgr::new());

    for &lang in SUPPORTED_LANGUAGES {
        let language = LiveLanguage::new(lang);
        let mut editor = window(&language, &fonts);
        let button = shown_image(&editor);
        editor.component_list.set_selected(Some(1));
        editor.settings_tab.set_selected(1);
        let update = editor.handle_action(LayoutEditorAction::new(
            LayoutEditorCommand::ChooseImage(button, None),
            language.reader(),
        ));
        assert!(matches!(
            update.message,
            Some(LayoutEditorWindowCommand::ChooseImage(..))
        ));
        assert_eq!(editor.editor_state().selected_component, 1);
        assert!(editor.active_settings_tab == SettingsTab::Component);
        let update = editor.handle_action(LayoutEditorAction::new(
            LayoutEditorCommand::ConfirmClose,
            language.reader(),
        ));
        assert!(matches!(
            update.message,
            Some(LayoutEditorWindowCommand::Close { apply: true })
        ));
    }
}

#[test]
fn a_chosen_image_reaches_its_row_after_a_theme_change_rebuilt_the_rows() {
    let fonts = FontContext::new(FontMgr::new());
    let language = LiveLanguage::new(Lang::English);
    let mut editor = window(&language, &fonts);
    let button = shown_image(&editor);
    let update = editor.handle_action(LayoutEditorAction::new(
        LayoutEditorCommand::ChooseImage(button.clone(), None),
        language.reader(),
    ));
    let Some(LayoutEditorWindowCommand::ChooseImage(row, None)) = update.message else {
        panic!("an image button asks for a chooser");
    };

    // The system theme changes while the chooser is open.
    editor.theme_changed();
    let rebuilt = shown_image(&editor);
    assert!(rebuilt != button);

    assert!(
        editor
            .image_control(row)
            .unwrap()
            .image
            .select_image_bytes(b"fixture.image".to_vec())
    );
    assert!(rebuilt.selected_image().is_some());
    assert!(button.selected_image().is_none());

    // A request from a row no panel shows is not passed on.
    let update = editor.handle_action(LayoutEditorAction::new(
        LayoutEditorCommand::ChooseImage(button, None),
        language.reader(),
    ));
    assert!(update.message.is_none());
}

#[test]
fn add_menu_accessibility_schedules_the_shared_control_without_a_window() {
    let fonts = FontContext::new(FontMgr::new());

    for &lang in SUPPORTED_LANGUAGES {
        let language = LiveLanguage::new(lang);
        let mut editor = window(&language, &fonts);
        let (tree, paths) = editor
            .accessibility_tree("fixture", &fonts, 500.0, 700.0)
            .unwrap()
            .into_parts();
        let (id, node) = tree
            .nodes
            .iter()
            .find(|(_, node)| {
                node.role() == Role::Button
                    && node.label() == Some(resolve(Label::AddComponent, lang))
            })
            .unwrap();

        assert_eq!(node.is_expanded(), Some(false));
        assert!(node.supports_action(Action::Expand));
        assert!(node.supports_action(Action::Collapse));

        let update = editor.handle_accessibility_action(
            &paths[id],
            &ActionRequest {
                action: Action::Expand,
                target_tree: TreeId::ROOT,
                target_node: *id,
                data: None,
            },
        );

        assert!(update.needs_redraw && update.message.is_none());
        assert!(editor.root.frame_request().deadline.is_some());
        editor.root.clear_focus();
        assert!(editor.root.frame_request().deadline.is_none());
    }
}
