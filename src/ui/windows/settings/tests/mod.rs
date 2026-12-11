//! Windowless Settings preview, validation and apply/cancel regressions.
//!
//! These use real controls and instance-local inputs without native windows or
//! persistence. Desktop event delivery has a separate ignored fixture.

pub mod appearance;
#[cfg(target_os = "windows")]
mod desktop;

mod automatic_language;
mod hotkeys;
mod permission;

#[test]
fn speedrun_com_choice_is_local_until_confirmation() {
    let mut window = window(SettingsPreferences {
        speedrun_com: false,
        ..opening()
    });
    assert!(!window.general_speedrun_com.get());
    window.general_speedrun_com.set(true);
    let lang = window.effective_language();
    assert!(matches!(
        window
            .handle_action(SettingsWindowAction::ConfirmClose(lang))
            .message,
        Some(SettingsWindowCommand::ApplySettings(SettingsPreferences {
            speedrun_com: true,
            ..
        }))
    ));
    assert!(matches!(
        window
            .handle_action(SettingsWindowAction::CancelClose(lang))
            .message,
        Some(SettingsWindowCommand::Close)
    ));
}

#[test]
fn applying_unchanged_settings_returns_every_opening_value() {
    // Every field differs from `opening()`, so a value the window dropped or
    // replaced with a default would show up as a difference.
    let opened = SettingsPreferences {
        hotkeys: HotkeyConfig {
            split: None,
            ..HotkeyConfig::default()
        },
        lang: Some(Lang::German),
        theme: ThemePreference::Light,
        always_on_top: true,
        save_on_reset: true,
        ignore_mouse_while_running: true,
        hardware_acceleration: false,
        speedrun_com: false,
        the_run: TheRunSettings {
            upload_key: "fixture.upload-key".to_owned(),
            live_tracking: false,
            stats_uploading: true,
        },
    };
    let mut window = window(opened.clone());
    let lang = window.effective_language();

    let Some(SettingsWindowCommand::ApplySettings(applied)) = window
        .handle_action(SettingsWindowAction::ConfirmClose(lang))
        .message
    else {
        panic!("confirming Settings applies them");
    };
    assert_eq!(applied.hotkeys, opened.hotkeys);
    // Lang has no equality; its stable name identifies the choice.
    assert_eq!(
        applied.lang.map(|lang| lang.name()),
        opened.lang.map(|lang| lang.name())
    );
    assert_eq!(applied.theme, opened.theme);
    assert_eq!(applied.always_on_top, opened.always_on_top);
    assert_eq!(applied.save_on_reset, opened.save_on_reset);
    assert_eq!(applied.ignore_mouse_while_running, opened.ignore_mouse_while_running);
    assert_eq!(applied.hardware_acceleration, opened.hardware_acceleration);
    assert_eq!(applied.speedrun_com, opened.speedrun_com);
    // TheRunSettings implements no Debug for assert_eq to print.
    assert!(applied.the_run == opened.the_run);
}

#[test]
fn settings_apply_the_saved_configuration_they_opened_on() {
    // The fixture gives neighboring switches different values, so a
    // preference read into the wrong control would apply the wrong value.
    let config: Config = serde_json::from_slice(include_bytes!(
        "../../../../../tests/fixtures/config-v1.json"
    ))
    .expect("the fixture is a valid configuration");
    let mut window = window(config.settings_preferences());
    let lang = window.effective_language();

    let Some(SettingsWindowCommand::ApplySettings(applied)) = window
        .handle_action(SettingsWindowAction::ConfirmClose(lang))
        .message
    else {
        panic!("confirming Settings applies them");
    };
    assert_eq!(
        applied.lang.map(|lang| lang.name()),
        Some(Lang::German.name())
    );
    assert_eq!(applied.theme, ThemePreference::Dark);
    assert!(!applied.hardware_acceleration);
    assert!(applied.always_on_top);
    assert!(!applied.save_on_reset);
    assert!(applied.speedrun_com);
    assert_eq!(
        applied.hotkeys.split,
        Some("Ctrl + Numpad1".parse().expect("the fixture's key parses"))
    );
    assert_eq!(applied.hotkeys.reset, None);
    assert!(applied.the_run.live_tracking && !applied.the_run.stats_uploading);
}

use crate::{
    localization::{self, Label},
    storage::config::{Config, SettingsPreferences, the_run::TheRunSettings},
    ui::{editor_controls::EditorControls, windows::settings::*},
};
use livesplit_core::settings::ImageId;
use livesplit_gui::{
    FontContext, PopupCommandQueue,
    accesskit::{self, ActionRequest, Role, Toggled, TreeId, TreeUpdate},
    graphics::text::FontMgr,
    theme::{Appearance, LiveAppearance},
};

/// The preferences a fresh configuration opens Settings with, with English
/// selected. Tests override only the fields they are about.
fn opening() -> SettingsPreferences {
    SettingsPreferences {
        hotkeys: HotkeyConfig::default(),
        lang: Some(Lang::English),
        theme: ThemePreference::Automatic,
        always_on_top: false,
        save_on_reset: false,
        ignore_mouse_while_running: false,
        hardware_acceleration: true,
        speedrun_com: true,
        the_run: TheRunSettings::default(),
    }
}

/// An English Automatic language, a dark appearance and no hotkey hook.
fn inputs() -> SettingsWindowInputs {
    SettingsWindowInputs {
        automatic_language: AutomaticLanguage::new(|| Lang::English),
        appearance: LiveAppearance::new(Appearance::Dark).reader(),
        hotkey_display_resolver: None,
        hotkey_permission_help: None,
    }
}

/// Settings opened on `opening` with the default inputs and test controls.
fn window(opening: SettingsPreferences) -> SettingsWindow {
    SettingsWindow::new(opening, inputs(), &EditorControls::for_tests())
}

#[track_caller]
fn assert_settings_landmarks(tree: &TreeUpdate, lang: Lang) {
    let mut mains = tree
        .nodes
        .iter()
        .filter(|(_, node)| node.role() == Role::Main);
    let (_, main) = mains
        .next()
        .expect("Settings exposes its primary work area");
    assert!(mains.next().is_none(), "Settings has one main landmark");

    let sections = [
        Label::GeneralHeading,
        Label::HotkeysHeading,
        Label::TheRunGgIntegration,
    ]
    .map(|label| {
        let (heading, _) = tree
            .nodes
            .iter()
            .find(|(_, node)| {
                node.role() == Role::Heading && node.label() == Some(resolve(label, lang))
            })
            .expect("each settings section has a visible localized heading");
        let (region, section) = tree
            .nodes
            .iter()
            .find(|(_, node)| node.role() == Role::Region && node.labelled_by() == [*heading])
            .expect("the heading names the settings region");
        assert_eq!(
            section.role_description(),
            cfg!(target_os = "windows").then(|| resolve(Label::RegionLandmarkType, lang)),
        );
        *region
    });
    assert_eq!(main.children(), sections);
}

#[test]
fn resolved_preview_language_reaches_settings_labels_and_apply_selection() {
    use crate::localization::{SUPPORTED_LANGUAGES, get_locale_opt, locale};

    // A tall logical viewport exposes every translated row for accessibility
    // inspection, independently of the scroll position of a native window.
    const VIEWPORT_WIDTH: f32 = 520.0;
    const VIEWPORT_HEIGHT: f32 = 2000.0;
    let fonts = FontContext::new(FontMgr::new());

    for &lang in SUPPORTED_LANGUAGES {
        let mut window = window(SettingsPreferences {
            lang: None,
            the_run: TheRunSettings {
                upload_key: "test-upload-key".to_owned(),
                live_tracking: true,
                stats_uploading: false,
            },
            ..opening()
        });
        window
            .general_language
            .set_selected(localization::dropdown_selected_index(Some(lang)));
        assert!(window.sync_language_preview());
        assert_eq!(get_locale_opt(window.preview_language), Some(locale(lang)));

        assert_eq!(
            window.general_language.items(),
            localization::dropdown_items_for(lang)
        );

        let title = resolve(Label::SettingsWindowTitle, lang);
        assert_eq!(window.definition(None).title, title);
        let (tree, _) = window
            .accessibility_tree(title, &fonts, VIEWPORT_WIDTH, VIEWPORT_HEIGHT)
            .expect("the in-memory settings tree lays out using embedded fonts")
            .into_parts();
        assert_settings_landmarks(&tree, lang);

        for (label, help) in [
            (Label::Language, Label::LanguageDescription),
            (Label::Theme, Label::ThemeDescription),
            (
                Label::TheRunGgUploadKey,
                Label::TheRunGgUploadKeyDescription,
            ),
            (
                Label::TheRunGgLiveTracking,
                Label::TheRunGgLiveTrackingDescription,
            ),
            (
                Label::TheRunGgStatsUploading,
                Label::TheRunGgStatsUploadingDescription,
            ),
        ] {
            let (caption, caption_node) = tree
                .nodes
                .iter()
                .find(|(_, node)| {
                    node.role() == Role::Label && node.value() == Some(resolve(label, lang))
                })
                .expect("each setting has a translated visible caption");
            let help = Some(resolve(help, lang));
            assert_eq!(caption_node.description(), help);

            assert!(tree.nodes.iter().any(|(_, node)| {
                matches!(
                    node.role(),
                    Role::ComboBox
                        | Role::TextInput
                        | Role::PasswordInput
                        | Role::Switch
                        | Role::CheckBox
                ) && node.labelled_by().contains(caption)
                    && node.description() == help
            }));
        }

        let (_, document) = tree
            .nodes
            .iter()
            .find(|(_, node)| node.role() == Role::Document)
            .unwrap();
        for label in [Label::Ok, Label::Cancel] {
            assert!(
                tree.nodes
                    .iter()
                    .any(|(id, node)| document.children().contains(id)
                        && node.role() == Role::Button
                        && node.label() == Some(resolve(label, lang))),
                "the window action stays outside the preferences landmark"
            );
        }

        match window
            .handle_action(SettingsWindowAction::ConfirmClose(lang))
            .message
        {
            Some(SettingsWindowCommand::ApplySettings(SettingsPreferences {
                lang: selected,
                ..
            })) => {
                assert_eq!(get_locale_opt(selected), Some(locale(lang)));
            }
            _ => panic!("valid settings produce an Apply command without applying it"),
        }
    }
}

#[test]
fn automatic_and_explicit_matching_language_keep_distinct_apply_and_cancel_state() {
    use crate::localization::{get_locale_opt, locale};

    let mut window = window(SettingsPreferences {
        lang: None,
        ..opening()
    });

    let resolved = window.effective_language();
    let original_choices = window.general_language.items();
    assert!(matches!(
        window
            .handle_action(SettingsWindowAction::ConfirmClose(resolved))
            .message,
        Some(SettingsWindowCommand::ApplySettings(SettingsPreferences {
            lang: None,
            ..
        }))
    ));
    window
        .general_language
        .set_selected(localization::dropdown_selected_index(Some(resolved)));
    assert!(window.sync_language_preview());
    assert_eq!(window.general_language.items(), original_choices);
    assert_eq!(locale(window.effective_language()), locale(resolved));

    match window
        .handle_action(SettingsWindowAction::ConfirmClose(resolved))
        .message
    {
        Some(SettingsWindowCommand::ApplySettings(SettingsPreferences {
            lang: selected, ..
        })) => {
            assert_eq!(get_locale_opt(selected), Some(locale(resolved)));
        }
        _ => panic!("an explicit matching language remains explicit in the Apply command"),
    }

    assert!(matches!(
        window
            .handle_action(SettingsWindowAction::CancelClose(resolved))
            .message,
        Some(SettingsWindowCommand::Close)
    ));
    assert!(window.preview_language.is_none());
    assert!(window.original_language.is_none());
}

// Interpreted edit commands edit through the portable engine; macOS edits text
// in the native view, so no such command reaches these fields there.
#[cfg(not(target_os = "macos"))]
#[test]
fn interpreted_credential_edits_refresh_dependent_controls_without_another_event() {
    use livesplit_gui::{WindowPresentation, accesskit::Action, text_input::EditCommand};

    let key = "00000000-0000-0000-0000-000000000000";
    let mut window = window(SettingsPreferences {
        the_run: TheRunSettings {
            upload_key: key.into(),
            live_tracking: true,
            stats_uploading: true,
        },
        ..opening()
    });
    let fonts = FontContext::new(FontMgr::new());
    let (tree, paths) = window
        .accessibility_tree("fixture", &fonts, 520.0, 2000.0)
        .unwrap()
        .into_parts();
    let (id, _) = tree
        .nodes
        .iter()
        .find(|(_, node)| node.role() == Role::PasswordInput)
        .unwrap();

    WindowWidget::handle_accessibility_action(
        &mut window,
        &paths[id],
        &ActionRequest {
            action: Action::Focus,
            target_tree: TreeId::ROOT,
            target_node: *id,
            data: None,
        },
    );

    let context = WindowPresentation::editing(&window).unwrap();
    assert!(!context.availability.can_copy && !context.availability.can_cut);

    for command in [EditCommand::SelectAll, EditCommand::DeleteSelection] {
        WindowWidget::handle_event(
            &mut window,
            Event::Edit {
                command,
                repeat: false,
                kill_buffer: &Default::default(),
                viewport: None,
            },
        );
    }

    assert_eq!(window.the_run.key.text(), "");

    assert!(
        context
            .target
            .matches(&WindowPresentation::editing(&window).unwrap().target)
    );

    let (tree, _) = window
        .accessibility_tree("fixture", &fonts, 520.0, 2000.0)
        .unwrap()
        .into_parts();
    let label = localization::resolve(Label::TheRunGgLiveTracking, window.effective_language());

    assert!(
        tree.nodes
            .iter()
            .all(|(_, node)| node.label() != Some(label))
    );

    WindowWidget::handle_event(
        &mut window,
        Event::Edit {
            command: EditCommand::Undo,
            repeat: false,
            kill_buffer: &Default::default(),
            viewport: None,
        },
    );

    assert_eq!(window.the_run.key.text(), key);
    let (tree, _) = window
        .accessibility_tree("fixture", &fonts, 520.0, 2000.0)
        .unwrap()
        .into_parts();

    assert!(
        tree.nodes
            .iter()
            .any(|(_, node)| node.label() == Some(label))
    );
}

#[test]
fn integration_controls_survive_previews_and_mask_the_accessibility_value() {
    let key = "00000000-0000-0000-0000-000000000000";
    let mut window = window(SettingsPreferences {
        the_run: TheRunSettings {
            upload_key: key.to_owned(),
            live_tracking: true,
            stats_uploading: true,
        },
        ..opening()
    });
    window.the_run.live_tracking.set(false);
    window.preview_language = Some(Lang::German);
    window.rebuild_root();
    window.preview_language = Some(Lang::English);
    window.rebuild_root();
    let (tree, paths) = window
        .accessibility_tree("Settings", &FontContext::new(FontMgr::new()), 520.0, 2000.0)
        .unwrap()
        .into_parts();
    let password = tree
        .nodes
        .iter()
        .find(|(_, node)| node.role() == Role::PasswordInput)
        .unwrap();
    assert_eq!(password.1.label(), Some("Upload Key"));
    assert_eq!(password.1.value(), Some("●".repeat(key.len()).as_str()));

    assert!(
        tree.nodes
            .iter()
            .any(|(_, node)| node.role() == Role::Button && node.label() == Some("Show text"))
    );

    assert!(tree.nodes.iter().all(|(_, node)| node.value() != Some(key)));
    let hotkeys_heading = tree
        .nodes
        .iter()
        .position(|(_, node)| node.label() == Some("Hotkeys"))
        .unwrap();
    let integration_label = localization::resolve(Label::TheRunGgIntegration, Lang::English);
    let integration_heading = tree
        .nodes
        .iter()
        .position(|(_, node)| node.label() == Some(integration_label))
        .unwrap();
    assert!(integration_heading > hotkeys_heading);
    let (link_id, link) = tree
        .nodes
        .iter()
        .find(|(_, node)| node.role() == Role::Link && node.label() == Some("Get Upload Key"))
        .unwrap();
    let input_bounds = password.1.bounds().unwrap();
    assert_eq!(link.url(), Some(crate::integrations::the_run::SETUP_URL));
    let link_bounds = link.bounds().unwrap();
    assert!((link_bounds.x0 - input_bounds.x1 - 6.0).abs() < 1.0);
    assert!(((link_bounds.y0 + link_bounds.y1) - (input_bounds.y0 + input_bounds.y1)).abs() < 1.0);

    // Exercise routing without actually opening the user's browser.
    let request = ActionRequest {
        action: accesskit::Action::Click,
        target_tree: TreeId::ROOT,
        target_node: *link_id,
        data: None,
    };

    assert!(matches!(
        window
            .root
            .handle_accessibility_action(&paths[link_id], &request)
            .message,
        Some(SettingsWindowAction::OpenTheRunSetup(_))
    ));
    let Some(SettingsWindowCommand::ApplySettings(SettingsPreferences { the_run, .. })) = window
        .handle_action(SettingsWindowAction::ConfirmClose(
            window.automatic_language.resolve(None),
        ))
        .message
    else {
        panic!("settings were not applied");
    };

    assert_eq!(the_run.upload_key, key);
    assert!(!the_run.live_tracking);
    assert!(the_run.stats_uploading);
    window
        .the_run
        .key
        .with_field_mut(|field| field.input.set_text_and_reset_history(String::new()));
    window.apply_control_updates(true);
    let (tree, _) = window
        .accessibility_tree("Settings", &FontContext::new(FontMgr::new()), 520.0, 2000.0)
        .unwrap()
        .into_parts();

    assert!(
        !tree
            .nodes
            .iter()
            .any(|(_, node)| node.label() == Some("Live Tracking"))
    );

    assert!(
        !tree
            .nodes
            .iter()
            .any(|(_, node)| node.label() == Some("Stats Uploading"))
    );

    assert!(matches!(
        window
            .handle_action(SettingsWindowAction::CancelClose(
                window.automatic_language.resolve(None)
            ))
            .message,
        Some(SettingsWindowCommand::Close)
    ));
}

#[test]
fn renderer_preference_is_applied_only_on_confirmation() {
    let mut window = window(opening());
    window.general_hardware_acceleration.set(false);
    // Theme/language preview and rebuilding must neither apply the renderer
    // choice nor discard the unconfirmed toggle state.
    assert!(window.apply_control_updates(true).message.is_none());
    window.rebuild_root();
    assert!(!window.general_hardware_acceleration.get());
    assert!(matches!(
        window
            .handle_action(SettingsWindowAction::ConfirmClose(
                window.automatic_language.resolve(None)
            ))
            .message,
        Some(SettingsWindowCommand::ApplySettings(SettingsPreferences {
            hardware_acceleration: false,
            ..
        }))
    ));
    assert!(matches!(
        window
            .handle_action(SettingsWindowAction::CancelClose(
                window.automatic_language.resolve(None)
            ))
            .message,
        Some(SettingsWindowCommand::Close)
    ));
}

#[test]
fn mouse_preference_is_applied_only_on_confirmation() {
    let mut window = window(opening());
    assert!(!window.general_ignore_mouse_while_running.get());
    window.general_ignore_mouse_while_running.set(true);
    // A language or appearance preview rebuilds the rows but must neither
    // apply the unconfirmed choice nor discard the toggle's draft.
    window.rebuild_root();
    assert!(window.general_ignore_mouse_while_running.get());

    assert!(matches!(
        window
            .handle_action(SettingsWindowAction::ConfirmClose(
                window.automatic_language.resolve(None)
            ))
            .message,
        Some(SettingsWindowCommand::ApplySettings(SettingsPreferences {
            ignore_mouse_while_running: true,
            ..
        }))
    ));
}

#[test]
fn mouse_control_is_named_and_reports_its_saved_value() {
    let mut window = window(opening());
    let fonts = FontContext::new(FontMgr::new());
    let (tree, _) = window
        .accessibility_tree("Settings", &fonts, 520.0, 1000.0)
        .unwrap()
        .into_parts();
    let switch = tree.nodes.iter().map(|(_, node)| node).find(|node| {
        node.role() == Role::Switch
            && node.label() == Some(resolve(Label::IgnoreMouseWhileRunning, Lang::English))
    });
    let switch = switch.expect("the mouse preference is an accessible switch");
    assert_eq!(switch.toggled(), Some(Toggled::False));
}

#[test]
fn renderer_control_is_named_and_only_shown_on_supported_platforms() {
    let mut window = window(SettingsPreferences {
        hardware_acceleration: false,
        ..opening()
    });
    let fonts = FontContext::new(FontMgr::new());
    let (tree, _) = window
        .accessibility_tree("Settings", &fonts, 520.0, 1000.0)
        .unwrap()
        .into_parts();
    let switch = tree.nodes.iter().map(|(_, node)| node).find(|node| {
        node.role() == Role::Switch && node.label() == Some("Use Hardware Acceleration")
    });
    assert_eq!(switch.is_some(), cfg!(target_os = "windows"));

    if let Some(switch) = switch {
        assert_eq!(switch.toggled(), Some(Toggled::False));
    }
}

#[test]
fn image_requests_from_rows_not_shown_are_ignored_and_applying_publishes_previews() {
    for &lang in localization::SUPPORTED_LANGUAGES {
        let queue = PopupCommandQueue::new();

        let mut window =
            SettingsWindow::new(opening(), inputs(), &EditorControls::new(queue.producer()));

        window
            .general_language
            .set_selected(localization::dropdown_selected_index(Some(lang)));
        window
            .general_theme
            .set_selected(Some(theme_dropdown_selected_index(ThemePreference::Light)));
        // The hotkey settings have no image row, so this button is no row's.
        let update = window.handle_action(SettingsWindowAction::ChooseImage {
            path: None,
            lang: Lang::English,
            handle: ImageSelectButtonHandle::new(ImageId::default()),
        });
        assert!(update.message.is_none());

        // The application applies the rows once it selected the image, which
        // publishes the previews the other rows' edits are waiting for.
        assert!(matches!(
            window.apply_settings_controls().message,
            Some(SettingsWindowCommand::PreviewUiPreferences { .. })
        ));

        assert_eq!(
            localization::get_locale_opt(window.preview_language),
            Some(localization::locale(lang))
        );

        assert_eq!(window.preview_theme, ThemePreference::Light);
        assert!(window.apply_control_updates(false).message.is_none());
        assert!(matches!(
            window
                .handle_action(SettingsWindowAction::CancelClose(lang))
                .message,
            Some(SettingsWindowCommand::Close)
        ));
    }
}
