//! Windowless loading/error footer, stable rules tabs and localized rule content.

use super::*;
use crate::{
    localization::SUPPORTED_LANGUAGES,
    speedrun_com::tests::{cached_service, failed_integration, info},
    windows::splits_editor_window::{
        action::SplitsEditorAction, layout::SPLITS_EDITOR_MIN_WIDTH, metadata::GameIconMenuAction,
        speedrun_com::Command,
    },
};
use livesplit_core::run::RunMetadata;
use livesplit_gui::{
    accesskit::{Live, Rect as AccessibilityRect, Role},
    widgets::{ButtonData, PopupMenuEntry, Slot, SuggestionOrder},
};
use std::collections::BTreeMap;

// Logical client dimensions cover the supported minimum, ordinary editor width
// and a roomy window. Status wrapping must never change the action geometry.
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
        window.speedrun_presentation.variables.set_child(Mounted);
        window.refresh_speedrun_com();
        window.refresh_speedrun_content();

        // Pointer ownership represents state held by the mounted widget, such
        // as a scroll position or a Markdown selection. A replacement loses it.
        assert!(window.shell.editor_panel.captures_pointer());
        assert!(window.speedrun_presentation.variables.captures_pointer());
    }
}

#[test]
fn games_without_site_fields_never_reserve_a_variables_section_gap() {
    let mut info = info();
    info.regions.clear();
    info.platforms.clear();
    info.game.variables.data.clear();
    info.game.ruleset.emulators_allowed = false;
    let mut window = window().with_speedrun_com_service(cached_service(info));
    window.editor.set_game_name("Game");
    window.rebuild_root();
    window.configure_speedrun_com(true);
    let fonts = FontContext::new(FontMgr::new());

    for game in ["Game", "Unknown", "Game"] {
        window.metadata.game_name.with_field_mut(|field| {
            field.input.set_text_and_reset_history(game.into());
        });
        window.apply_non_action_update(Update::none());
        let mut section = Slot::new(window.speedrun_presentation.variables.clone());

        assert_eq!(
            section
                .measure(&fonts, SPLITS_EDITOR_MIN_WIDTH)
                .unwrap()
                .height,
            0.0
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
            // states so cached geometry also responds to status replacement.
            editor.configure_speedrun_com(true);

            for failed in [false, true] {
                if failed {
                    editor.speedrun_com = failed_integration();
                    editor.sync_speedrun_presentation();
                }

                for (width, expected) in FOOTER_WIDTHS.into_iter().zip(&baseline) {
                    let actual = footer_bounds(&mut editor, &fonts, width);

                    for (actual, expected) in actual.into_iter().zip(expected) {
                        // A narrow status may wrap and make the footer taller.
                        // The actions keep their size and right alignment while
                        // their vertical centering follows that taller row.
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
        include_bytes!(concat!(env!("OUT_DIR"), "/app-icon.png")).as_slice().into(),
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

#[test]
fn loading_status_stays_in_the_footer_and_rules_stay_beside_variables() {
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
        let loading = tree
            .nodes
            .iter()
            .find(|(_, node)| node.label() == Some(resolve(Label::LoadingSpeedrunCatalogue, lang)))
            .unwrap()
            .1
            .clone();
        let confirm = tree
            .nodes
            .iter()
            .find(|(_, node)| node.label() == Some(resolve(Label::Ok, lang)))
            .unwrap()
            .1
            .bounds()
            .unwrap();
        let bounds = loading.bounds().unwrap();

        assert_eq!(loading.live(), Some(Live::Polite));
        assert!(bounds.y0 > 350.0 && bounds.x1 <= confirm.x0);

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
fn failed_downloads_offer_a_localized_retry_without_hiding_rules() {
    let fonts = FontContext::new(FontMgr::new());

    for &lang in SUPPORTED_LANGUAGES {
        let language = LiveLanguage::new(lang);
        let mut editor = window_with_language(&language);
        editor.speedrun_com = failed_integration();
        let state = editor.editor_state();
        editor.rebuild_content(&state);

        let (tree, _) = editor
            .accessibility_tree("fixture", &fonts, 800.0, 700.0)
            .unwrap()
            .into_parts();

        assert!(
            tree.nodes
                .iter()
                .any(|(_, node)| node.label() == Some(resolve(Label::SpeedrunComLoadError, lang)))
        );

        assert!(tree.nodes.iter().any(|(_, node)| node.role() == Role::Link
            && node.label() == Some(resolve(Label::RetrySpeedrunCom, lang))));

        assert_eq!(
            editor.shell.timing_tabs.items()[3],
            resolve(Label::Rules, lang)
        );

        let action =
            SplitsEditorCommand::SpeedrunCom(Command::Retry).with_language(&language.reader());
        assert_eq!(action.label(), resolve(Label::RetrySpeedrunCom, lang));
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
            .any(|(_, node)| node.label() == Some("Category rules"))
    );

    editor
        .shell
        .timing_tabs
        .set_selected(SplitsEditorTab::AutoSplitter.index(true));
    editor.apply_non_action_update(Update::none());
    assert!(editor.shell.active_tab == SplitsEditorTab::AutoSplitter);
}
