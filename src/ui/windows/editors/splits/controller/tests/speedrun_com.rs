//! Windowless loading/error status, stable rules tabs and localized rule content.

use crate::{
    integrations::speedrun_com::{
        Status,
        tests::{
            Downloads, cached_service, downloads, failed_game_integration, failed_integration,
            failed_partial_integration, info, with_executor,
        },
    },
    localization::SUPPORTED_LANGUAGES,
    ui::windows::editors::splits::{
        controller::tests::{
            appearance::{PIXEL_BYTES, WIDTH, paint, tree},
            *,
        },
        metadata::{GameIconMenuAction, MetadataFieldStatus},
        shell::{
            action::SplitsEditorAction, layout::SPLITS_EDITOR_MIN_WIDTH,
            style::variables_table_style,
        },
        speedrun_com::Command,
    },
};
use livesplit_core::run::RunMetadata;
use livesplit_gui::{
    BackgroundExecutor,
    accesskit::{
        Action, ActionRequest, Live, Node, NodeId, Rect as AccessibilityRect, Role, TreeId,
    },
    widgets::{ButtonData, PopupMenuEntry, Slot, SuggestionOrder, Table},
};
use std::collections::BTreeMap;

// Logical client dimensions cover the supported minimum, ordinary editor width
// and a roomy window. Speedrun.com's status must never change the action geometry.
const FOOTER_WIDTHS: [f32; 3] = [SPLITS_EDITOR_MIN_WIDTH, 800.0, 1200.0];
const FOOTER_TEST_HEIGHT: f32 = 700.0;

#[track_caller]
fn assert_metadata(actual: &RunMetadata, expected: &RunMetadata) {
    let variables = |metadata: &RunMetadata| {
        metadata
            .speedrun_com_variables()
            .map(|(name, value)| (name.to_owned(), value.to_owned()))
            .collect::<BTreeMap<_, _>>()
    };

    assert_eq!(variables(actual), variables(expected));
    let mut actual = actual.clone();
    let mut expected = expected.clone();
    actual.speedrun_com_variables.clear();
    expected.speedrun_com_variables.clear();
    assert_eq!(actual, expected);
}

#[test]
fn temporary_name_edits_preserve_site_metadata_with_integration_on_or_off() {
    for enabled in [true, false] {
        let mut window = window().with_speedrun_com_service(cached_service(info()));
        window.editor.set_game_name("Game");
        window.editor.set_category_name("Any%");
        window.editor.set_platform_name("Console");
        window.editor.set_region_name("Region");
        window.editor.set_emulator_usage(true);
        window
            .editor
            .set_speedrun_com_variable("Category Variable", "First");
        window.editor.set_speedrun_com_variable("Global", "Hard");
        window.rebuild_root();
        window.configure_speedrun_com(enabled);
        let expected = window.editor.run().metadata().clone();

        for text in ["Gam", "Game"] {
            window.metadata.game_name.with_field_mut(|field| {
                field.input.set_text_and_reset_history(text.into());
            });
            window.apply_non_action_update(Update::none());

            if !enabled {
                assert_metadata(window.editor.run().metadata(), &expected);
            }
        }

        assert_metadata(window.editor.run().metadata(), &expected);

        for text in ["Any", "Any%"] {
            window.metadata.category_name.with_field_mut(|field| {
                field.input.set_text_and_reset_history(text.into());
            });
            window.apply_non_action_update(Update::none());
        }

        assert_metadata(window.editor.run().metadata(), &expected);
    }
}

#[test]
fn suggestion_refresh_keeps_every_active_tab_and_unchanged_rules_mounted() {
    struct Mounted;

    impl Widget<SplitsEditorAction> for Mounted {
        fn handle_event(&mut self, _: Event<'_>) -> Update<SplitsEditorAction> {
            Update::none()
        }

        fn captures_pointer(&self) -> bool {
            true
        }
    }

    let mut window = window().with_speedrun_com_service(cached_service(info()));
    window.editor.set_game_name("Game");
    window.editor.set_category_name("Any%");
    window.rebuild_root();
    window.configure_speedrun_com(true);

    for tab in SplitsEditorTab::visible(true) {
        window.shell.active_tab = *tab;
        window.rebuild_root();
        window.shell.editor_panel.set_child(Mounted);
        window.refresh_speedrun_com();
        window.refresh_speedrun_content();

        // Pointer ownership represents state held by the mounted widget, such
        // as a scroll position or a Markdown selection. A replacement loses it.
        assert!(window.shell.editor_panel.captures_pointer());
    }
}

#[test]
fn custom_and_site_fields_share_uninterrupted_rows_as_metadata_changes() {
    const CUSTOM: &str = "route.note";
    let fonts = FontContext::new(FontMgr::new());
    let mut window = window().with_speedrun_com_service(cached_service(info()));
    window.editor.set_category_name("Any%");
    window.editor.add_custom_variable(CUSTOM);
    window.shell.active_tab = SplitsEditorTab::Variables;
    window.rebuild_root();
    window.configure_speedrun_com(true);

    let mut panel = Slot::new(window.shell.editor_panel.clone());
    let style = variables_table_style(window.appearance.get());
    let mut first_custom_top = None;

    // Four dropdowns and an emulator switch flip the first custom stripe.
    // Their measured height is the only space they should insert above it.
    for (game, site_rows) in [("", 0), ("Game", 5), ("", 0)] {
        window.editor.set_game_name(game);
        window.refresh_speedrun_com();
        let pixels = paint(&mut panel, &fonts);
        let (tree, _) = tree(&panel).into_parts();
        let bounds = tree
            .nodes
            .iter()
            .find(|(_, node)| node.role() == Role::TextInput && node.label() == Some(CUSTOM))
            .unwrap()
            .1
            .bounds()
            .unwrap();
        let top = *first_custom_top.get_or_insert(bounds.y0);
        let site_height = window
            .speedrun_fields
            .append_rows(
                Table::with_style(style.clone()),
                window.language.get(),
                window.appearance.get(),
                &window.controls.popups,
            )
            .measure(&fonts, WIDTH as f32)
            .unwrap()
            .height;
        assert_eq!(bounds.y0 - top, f64::from(site_height));
        let expected = if site_rows == 0 {
            style.odd_fill
        } else {
            style.even_fill
        };
        let y = (0.5 * (bounds.y0 + bounds.y1)) as usize;
        // The row stripe continues through the space reserved inside the
        // cells for the scrollbar, on both sides of the common column grid.
        for x in [2, WIDTH as usize - 2, WIDTH as usize - 10] {
            let offset = (y * WIDTH as usize + x) * PIXEL_BYTES;
            assert_eq!(
                &pixels[offset..offset + PIXEL_BYTES],
                &[expected.r(), expected.g(), expected.b(), expected.a()]
            );
        }

        if site_rows != 0 {
            let dropdown = tree
                .nodes
                .iter()
                .find(|(_, n)| n.role() == Role::ComboBox)
                .unwrap();
            assert_eq!(bounds.x0, dropdown.1.bounds().unwrap().x0);
        }
    }
}

#[test]
fn site_row_changes_preserve_the_active_custom_control_and_its_draft() {
    let mut window = window().with_speedrun_com_service(cached_service(info()));
    window.editor.add_custom_variable("route.note");
    window.shell.active_tab = SplitsEditorTab::Variables;
    window.rebuild_root();
    window.configure_speedrun_com(true);

    let mut panel = Slot::new(window.shell.editor_panel.clone());
    let fonts = FontContext::new(FontMgr::new());
    panel.layout(&fonts, Rect::from_wh(700.0, 500.0)).unwrap();
    assert!(panel.focus_last()); // The custom variable's remove button.

    for role in [Role::Button, Role::TextInput] {
        if role == Role::TextInput {
            assert!(panel.advance_focus_within(true));
            window.variables.variable_rows[0]
                .value
                .with_field_mut(|field| {
                    field.input.insert_text("edited draft");
                    field.input.set_selection(7, 12);
                });
        }
        let (before, paths) = tree(&panel).into_parts();
        let target = before.focus;
        let path = &paths[&target];
        for game in ["Game", ""] {
            window.editor.set_game_name(game);
            window.refresh_speedrun_com();
            panel.layout(&fonts, Rect::from_wh(700.0, 500.0)).unwrap();
            assert_eq!(tree(&panel).into_parts().0.focus, target);
            if role == Role::Button {
                assert!(panel.clear_focus());
                panel.handle_accessibility_action(
                    path,
                    &ActionRequest {
                        action: Action::Focus,
                        target_tree: TreeId::ROOT,
                        target_node: target,
                        data: None,
                    },
                );
            }
            let (tree, _) = tree(&panel).into_parts();
            assert_eq!(tree.focus, target);
            let focused = tree.nodes.iter().find(|(id, _)| *id == tree.focus).unwrap();
            assert_eq!(focused.1.role(), role);

            if role == Role::TextInput {
                window.variables.variable_rows[0]
                    .value
                    .with_field_mut(|field| {
                        assert_eq!(field.input.text(), "edited draft");
                        assert_eq!(field.input.selected_text().as_deref(), Some("draft"));
                    });
            }
        }
    }
}

#[test]
fn the_empty_hint_tracks_the_whole_variables_table() {
    let mut window = window().with_speedrun_com_service(cached_service(info()));
    window.shell.active_tab = SplitsEditorTab::Variables;
    window.rebuild_root();
    window.configure_speedrun_com(true);
    let mut panel = Slot::new(window.shell.editor_panel.clone());
    let fonts = FontContext::new(FontMgr::new());

    for (game, empty) in [("", true), ("Game", false), ("", true)] {
        window.editor.set_game_name(game);
        window.refresh_speedrun_com();
        panel.layout(&fonts, Rect::from_wh(700.0, 500.0)).unwrap();
        let (tree, _) = tree(&panel).into_parts();
        assert_eq!(
            tree.nodes.iter().any(|(_, node)| node.role() == Role::Label
                && node.value() == Some(window.resolve(Label::NoVariables))),
            empty
        );
        assert_eq!(
            tree.nodes
                .iter()
                .any(|(_, node)| node.role() == Role::ComboBox),
            !empty
        );
    }
}

#[track_caller]
fn footer_bounds(
    editor: &mut SplitsEditorWindow,
    fonts: &FontContext,
    width: f32,
) -> [AccessibilityRect; 2] {
    let lang = editor.language.get();
    let (tree, _) = editor
        .accessibility_tree("fixture", fonts, width, FOOTER_TEST_HEIGHT)
        .unwrap()
        .into_parts();

    let bounds_for = |label| {
        tree.nodes
            .iter()
            .find(|(_, node)| {
                node.role() == Role::Button && node.label() == Some(resolve(label, lang))
            })
            .and_then(|(_, node)| node.bounds())
    };

    [
        bounds_for(Label::Ok).expect("the localized OK button exposes its laid-out bounds"),
        bounds_for(Label::Cancel).expect("the localized Cancel button exposes its laid-out bounds"),
    ]
}

#[test]
fn loading_and_retry_status_preserve_localized_footer_button_geometry() {
    let fonts = FontContext::new(FontMgr::new());

    for &lang in SUPPORTED_LANGUAGES {
        let language = LiveLanguage::new(lang);

        for appearance in [Appearance::Light, Appearance::Dark] {
            let mut editor = window_with_appearance(&language, appearance);
            let baseline = FOOTER_WIDTHS.map(|width| footer_bounds(&mut editor, &fonts, width));

            // Reuse the mounted footer across absent, loading and error/retry
            // states: none of them may move the actions.
            editor.configure_speedrun_com(true);

            for failed in [false, true] {
                if failed {
                    editor.speedrun_com = failed_integration();
                    editor.sync_speedrun_presentation();
                }

                for (width, expected) in FOOTER_WIDTHS.into_iter().zip(&baseline) {
                    let actual = footer_bounds(&mut editor, &fonts, width);

                    for (actual, expected) in actual.into_iter().zip(expected) {
                        assert_eq!(
                            (actual.x0, actual.x1, actual.height()),
                            (expected.x0, expected.x1, expected.height()),
                            "{} at {width}px, retry={failed}",
                            lang.name(),
                        );
                    }
                }
            }

            editor.configure_speedrun_com(false);

            for (width, expected) in FOOTER_WIDTHS.into_iter().zip(baseline) {
                assert_eq!(footer_bounds(&mut editor, &fonts, width), expected);
            }
        }
    }
}

#[test]
fn category_popup_order_is_alphabetical_independently_of_site_integration() {
    for &lang in SUPPORTED_LANGUAGES {
        let mut editor = window_with_language(&LiveLanguage::new(lang));

        for enabled in [true, false] {
            editor.configure_speedrun_com(enabled);
            editor.metadata.category_name.with_field_mut(|field| {
                assert_eq!(field.data.suggestion_order(), SuggestionOrder::Alphabetical);
            });
            editor.metadata.game_name.with_field_mut(|field| {
                assert_eq!(field.data.suggestion_order(), SuggestionOrder::Similarity);
            });
        }
    }
}

#[test]
fn game_icon_menu_keeps_manual_actions_with_or_without_speedrun_com() {
    let icon = RunImage::new(
        include_bytes!(concat!(env!("OUT_DIR"), "/app-icon.png"))
            .as_slice()
            .into(),
        RunImage::ICON,
    );

    for &lang in SUPPORTED_LANGUAGES {
        let mut editor = window_with_language(&LiveLanguage::new(lang));

        for enabled in [false, true] {
            editor.configure_speedrun_com(enabled);

            assert!(
                editor.metadata.game_icon_menu.entries()
                    == [PopupMenuEntry::action(
                        GameIconMenuAction::SetIcon.id(),
                        resolve(Label::SetIcon, lang),
                    )]
            );

            editor.editor.set_game_icon(icon.clone());
            editor.rebuild_root();

            assert!(
                editor.metadata.game_icon_menu.entries()
                    == [
                        PopupMenuEntry::action(
                            GameIconMenuAction::SetIcon.id(),
                            resolve(Label::SetIcon, lang),
                        ),
                        PopupMenuEntry::action(
                            GameIconMenuAction::RemoveIcon.id(),
                            resolve(Label::RemoveIcon, lang),
                        ),
                    ]
            );

            // Old queued download IDs must be ignored, never reinterpreted as a
            // manual edit when a popup result outlives its original menu snapshot.
            for old_download_id in [2, 3] {
                let result = PopupResult::new(
                    editor.metadata.game_icon_menu_source.clone(),
                    PopupValue::Menu(old_download_id),
                );

                assert!(editor.apply_popup_result(&result).is_none());
            }

            let result = PopupResult::new(
                editor.metadata.game_icon_menu_source.clone(),
                PopupValue::Menu(GameIconMenuAction::RemoveIcon.id()),
            );

            assert!(editor.apply_popup_result(&result).unwrap().needs_redraw);
            assert!(editor.run().game_icon().is_empty());
        }
    }
}

/// Whether `inner` lies within `outer`, as laid-out accessibility bounds.
fn contains(outer: AccessibilityRect, inner: AccessibilityRect) -> bool {
    inner.x0 >= outer.x0 && inner.x1 <= outer.x1 && inner.y0 >= outer.y0 && inner.y1 <= outer.y1
}

/// The laid-out bounds of the metadata field labeled `field`.
#[track_caller]
fn field_bounds(nodes: &[(NodeId, Node)], field: Label, lang: Lang) -> AccessibilityRect {
    nodes
        .iter()
        .find(|(_, node)| {
            node.role() == Role::EditableComboBox && node.label() == Some(resolve(field, lang))
        })
        .and_then(|(_, node)| node.bounds())
        .expect("the metadata field exposes its bounds")
}

#[test]
fn empty_variables_and_loading_rules_align_when_switching_tabs() {
    let fonts = FontContext::new(FontMgr::new());
    let mut editor = window();
    editor.configure_speedrun_com(true);

    let [variables, rules] = [
        (SplitsEditorTab::Variables, Label::NoVariables),
        (SplitsEditorTab::Rules, Label::LoadingSpeedrunCatalogue),
    ]
    .map(|(tab, label)| {
        editor.shell.active_tab = tab;
        editor.rebuild_root();
        let mut panel = Slot::new(editor.shell.editor_panel.clone());
        panel.layout(&fonts, Rect::from_wh(700.0, 500.0)).unwrap();
        let (tree, _) = tree(&panel).into_parts();
        let bounds = tree
            .nodes
            .iter()
            .find(|(_, node)| {
                node.role() == Role::Label && node.value() == Some(editor.resolve(label))
            })
            .and_then(|(_, node)| node.bounds())
            .expect("the tab exposes its status message");
        (bounds.x0, bounds.y0)
    });

    assert_eq!(variables, rules);
}

#[test]
fn loading_status_spins_on_the_game_name_and_rules_stay_beside_variables() {
    let fonts = FontContext::new(FontMgr::new());

    for &lang in SUPPORTED_LANGUAGES {
        let language = LiveLanguage::new(lang);
        let mut editor = window_with_language(&language);
        editor.configure_speedrun_com(true);

        assert_eq!(
            editor.shell.timing_tabs.items(),
            [
                Label::RealTime,
                Label::GameTime,
                Label::Variables,
                Label::Rules,
                Label::AutoSplitter
            ]
            .map(|label| resolve(label, lang)),
        );

        let (tree, _) = editor
            .accessibility_tree("fixture", &fonts, 800.0, 700.0)
            .unwrap()
            .into_parts();
        // Loading the games the field suggests spins on the field itself,
        // announced politely, and nowhere else.
        let label = resolve(Label::LoadingSpeedrunCatalogue, lang);
        let mut loading = tree
            .nodes
            .iter()
            .filter(|(_, node)| node.label() == Some(label));
        let (_, spinner) = loading.next().expect("loading is announced");
        assert!(loading.next().is_none(), "loading shows only once");
        assert_eq!(spinner.role(), Role::ProgressIndicator);
        assert_eq!(spinner.live(), Some(Live::Polite));
        let field = field_bounds(&tree.nodes, Label::Game, lang);
        let corner = spinner.bounds().unwrap();
        assert!(contains(field, corner));
        assert_eq!((corner.x1, corner.y0), (field.x1, field.y0));
        assert!(corner.y1 < field.y1);

        editor
            .editor
            .select_timing_method(livesplit_core::TimingMethod::GameTime);
        editor.shell.active_tab = SplitsEditorTab::Rules;
        editor
            .shell
            .timing_tabs
            .set_selected(SplitsEditorTab::Rules.index(true));
        editor.configure_speedrun_com(false);

        assert!(editor.shell.active_tab == SplitsEditorTab::GameTime);

        assert_eq!(
            editor.shell.timing_tabs.selected(),
            SplitsEditorTab::GameTime.index(false)
        );

        assert_eq!(editor.shell.timing_tabs.items().len(), 4);
    }
}

#[test]
fn failed_downloads_retry_from_the_field_they_load_suggestions_for() {
    let fonts = FontContext::new(FontMgr::new());
    // Retries start downloads that never run, so the test needs no network.
    let (executor, _runtime) =
        BackgroundExecutor::idle_for_tests().expect("the idle test runtime starts");

    for &lang in SUPPORTED_LANGUAGES {
        // The game list fails on the game name, the game's details on the
        // category; each retry starts its download again. The fixtures are
        // called here rather than passed as function pointers: a pointer
        // drops `failed_game_integration`'s #[track_caller], which points
        // its fixture failures at this test.
        for (integration, field, retried, restarted) in [
            (
                failed_integration(),
                Label::Game,
                Status::LoadingCatalogue,
                Downloads {
                    catalogue: true,
                    game: false,
                },
            ),
            (
                failed_game_integration(),
                Label::Category,
                Status::LoadingGame,
                Downloads {
                    catalogue: false,
                    game: true,
                },
            ),
        ] {
            let language = LiveLanguage::new(lang);
            let mut editor = window_with_language(&language);
            // The game whose details can be downloaded again. The window
            // takes the run's name from its field.
            editor.editor.set_game_name("Game");
            editor.metadata.game_name.with_field_mut(|field| {
                field.input.set_text_and_reset_history("Game".into());
            });
            editor.speedrun_com = with_executor(integration, executor.clone());
            editor.sync_speedrun_presentation();
            let state = editor.editor_state();
            editor.rebuild_content(&state);

            let (tree, paths) = editor
                .accessibility_tree("fixture", &fonts, 800.0, 700.0)
                .unwrap()
                .into_parts();

            // The field's warning sign is a localized retry button whose
            // description says what failed and that it retries. Only that
            // field has one.
            let retry_label = resolve(Label::RetrySpeedrunCom, lang);
            let mut retries = tree.nodes.iter().filter(|(_, node)| {
                node.role() == Role::Button && node.label() == Some(retry_label)
            });
            let (retry_id, retry) = retries.next().expect("a failure offers its retry");
            assert!(retries.next().is_none(), "one field retries");
            assert_eq!(
                retry.description(),
                Some(resolve(Label::SpeedrunComLoadErrorRetry, lang))
            );
            assert!(contains(
                field_bounds(&tree.nodes, field, lang),
                retry.bounds().unwrap()
            ));

            // Activating it reaches the window, which takes the request.
            let update = editor.handle_accessibility_action(
                &paths[retry_id],
                &ActionRequest {
                    action: Action::Click,
                    target_tree: TreeId::ROOT,
                    target_node: *retry_id,
                    data: None,
                },
            );
            assert!(update.needs_redraw);

            for field in [&editor.metadata.game_name, &editor.metadata.category_name] {
                assert!(!field.with_field_mut(|field| field.data.retry_requested));
            }

            // The window restarted the failed download. The status alone
            // would also show the game list loading with no download.
            assert_eq!(editor.speedrun_com.status(), retried);
            assert_eq!(downloads(&editor.speedrun_com), restarted);

            // A failure does not hide the rules.
            assert_eq!(
                editor.shell.timing_tabs.items()[3],
                resolve(Label::Rules, lang)
            );
        }

        let language = LiveLanguage::new(lang);
        let action =
            SplitsEditorCommand::SpeedrunCom(Command::Retry).with_language(&language.reader());
        assert_eq!(action.label(), resolve(Label::RetrySpeedrunCom, lang));
    }
}

#[test]
fn a_failed_partial_download_keeps_the_dropdown_and_retries_from_the_game_field() {
    let fonts = FontContext::new(FontMgr::new());
    let mut editor = window();
    editor.editor.set_game_name("First");
    editor
        .metadata
        .game_name
        .with_field_mut(|field| field.input.set_text_and_reset_history("First".into()));
    editor.speedrun_com = failed_partial_integration();
    editor.refresh_speedrun_com();
    editor.sync_speedrun_presentation();
    editor.shell.active_tab = SplitsEditorTab::Rules;
    editor.rebuild_root();
    assert_eq!(editor.speedrun_com.status(), Status::CatalogueFailed);
    editor.metadata.game_name.with_field_mut(|field| {
        assert_eq!(
            field.data.suggestions.borrow().as_slice(),
            ["First page game"]
        );
        assert!(matches!(
            field.data.status,
            Some(MetadataFieldStatus::Failed { .. })
        ));
    });

    let (tree, paths) = editor
        .accessibility_tree("fixture", &fonts, 800.0, 700.0)
        .unwrap()
        .into_parts();
    let retry = editor.resolve(Label::RetrySpeedrunCom);
    let game_bounds = field_bounds(&tree.nodes, Label::Game, editor.language.get());
    let mut retries = tree
        .nodes
        .iter()
        .filter(|(_, node)| node.role() == Role::Button && node.label() == Some(retry));
    let (id, button) = retries.next().expect("the game field offers retry");
    assert!(retries.next().is_none());
    assert!(contains(game_bounds, button.bounds().unwrap()));
    assert!(button.supports_action(Action::Click));
    let (executor, _runtime) = BackgroundExecutor::idle_for_tests().unwrap();
    editor.speedrun_com = with_executor(editor.speedrun_com, executor);
    editor.handle_accessibility_action(
        &paths[id],
        &ActionRequest {
            action: Action::Click,
            target_tree: TreeId::ROOT,
            target_node: *id,
            data: None,
        },
    );
    assert!(downloads(&editor.speedrun_com).catalogue);
    assert_eq!(editor.speedrun_com.suggestions(), ["First page game"]);
    assert_eq!(editor.metadata.game_name.text(), "First");
    let (tree, paths) = editor
        .accessibility_tree("fixture", &fonts, 800.0, 700.0)
        .unwrap()
        .into_parts();
    let (id, game) = tree
        .nodes
        .iter()
        .find(|(_, node)| {
            node.label() == Some(editor.resolve(Label::Game))
                && node.role() == Role::EditableComboBox
        })
        .expect("the game field offers suggestions");
    assert!(game.supports_action(Action::Expand));
    assert!(
        tree.nodes
            .iter()
            .any(|(_, node)| node.role() == Role::ProgressIndicator
                && node.label() == Some(editor.resolve(Label::LoadingSpeedrunCatalogue)))
    );
    let open = editor.handle_accessibility_action(
        &paths[id],
        &ActionRequest {
            action: Action::Expand,
            target_tree: TreeId::ROOT,
            target_node: *id,
            data: None,
        },
    );
    assert!(open.needs_redraw);
    assert!(editor.shell.root.frame_request().deadline.is_some());
}

#[test]
fn rule_image_failures_report_above_the_rules_with_a_retry() {
    const IMAGE: &str = "https://example.org/rule.png";
    let fonts = FontContext::new(FontMgr::new());

    for &lang in SUPPORTED_LANGUAGES {
        // Without a background executor the rules' image stays queued until
        // the test fails it, as a download or decode would.
        let mut info = info();
        info.categories[0].rules = Some(format!(
            "Category rules

![Rule]({IMAGE})"
        ));
        let language = LiveLanguage::new(lang);
        let mut editor =
            window_with_language(&language).with_speedrun_com_service(cached_service(info));
        editor.editor.set_game_name("Game");
        editor.editor.set_category_name("Any%");
        editor.configure_speedrun_com(true);
        editor
            .shell
            .timing_tabs
            .set_selected(SplitsEditorTab::Rules.index(true));
        editor.apply_non_action_update(Update::none());
        editor.speedrun_rules.resources.reject_image(IMAGE);
        editor.sync_speedrun_presentation();

        let (tree, _) = editor
            .accessibility_tree("fixture", &fonts, 800.0, 700.0)
            .unwrap()
            .into_parts();
        let bounds = |label| {
            tree.nodes
                .iter()
                .find(|(_, node)| node.role() == Role::Label && node.value() == Some(label))
                .and_then(|(_, node)| node.bounds())
                .unwrap_or_else(|| panic!("{label:?} is laid out"))
        };

        // The failure sits above the rules it concerns, offering a retry,
        // and nothing reports speedrun.com work on the game name field.
        let error = bounds(resolve(Label::RuleImagesError, lang));
        let rules = bounds("Category rules");
        assert!(error.y1 <= rules.y0);
        assert!(
            tree.nodes
                .iter()
                .any(|(_, node)| node.role() == Role::Button
                    && node.url().is_none()
                    && node.label() == Some(resolve(Label::RetrySpeedrunCom, lang)))
        );
        assert!(
            !tree
                .nodes
                .iter()
                .any(|(_, node)| node.role() == Role::ProgressIndicator)
        );
    }
}

#[test]
fn cached_rules_are_available_without_requests_and_auto_splitter_keeps_its_identity() {
    let fonts = FontContext::new(FontMgr::new());
    let mut editor = window().with_speedrun_com_service(cached_service(info()));
    editor.editor.set_game_name("Game");
    editor.editor.set_category_name("Any%");
    editor.configure_speedrun_com(true);
    editor
        .shell
        .timing_tabs
        .set_selected(SplitsEditorTab::Rules.index(true));
    editor.apply_non_action_update(Update::none());

    let (tree, _) = editor
        .accessibility_tree("fixture", &fonts, 800.0, 700.0)
        .unwrap()
        .into_parts();

    assert!(
        !tree
            .nodes
            .iter()
            .any(|(_, node)| node.role() == Role::Heading && node.label() == Some("Any%"))
    );

    assert!(
        tree.nodes
            .iter()
            .any(|(_, node)| node.role() == Role::Label && node.value() == Some("Category rules"))
    );

    editor
        .shell
        .timing_tabs
        .set_selected(SplitsEditorTab::AutoSplitter.index(true));
    editor.apply_non_action_update(Update::none());
    assert!(editor.shell.active_tab == SplitsEditorTab::AutoSplitter);
}
