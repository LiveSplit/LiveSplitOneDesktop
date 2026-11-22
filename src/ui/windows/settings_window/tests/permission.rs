//! Permission controls route an explicit action without replacing settings drafts.
//!
//! The test supplies help as ordinary view data, so every language and appearance
//! is covered without querying permissions, opening windows or creating hooks.

use crate::{
    localization::{self, AutomaticLanguage, Label, resolve},
    storage::config::appearance::ThemePreference,
    timer::hotkeys::HotkeyDisplayResolver,
    ui::{
        commands::SettingsWindowCommand,
        windows::{
            EditorControls, WindowContent, WindowWidget,
            settings_table::SettingBinding,
            settings_window::{
                SettingsWindow, SettingsWindowLanguageInputs, SettingsWindowThemeInputs,
            },
        },
    },
};
use livesplit_core::{HotkeyConfig, SharedTimer};
use livesplit_gui::{
    FontContext, PopupCommandQueue,
    accesskit::{Action, ActionRequest, Role, TreeId},
    graphics::text::FontMgr,
    theme::{Appearance, LiveAppearance},
};

#[test]
fn explicit_access_action_is_localized_accessible_and_preserves_drafts() {
    // A tall windowless viewport exposes every translated row and the action.
    const WIDTH: f32 = 520.0;
    const HEIGHT: f32 = 2000.0;
    let fonts = FontContext::new(FontMgr::new());

    for &lang in localization::SUPPORTED_LANGUAGES {
        for appearance in [Appearance::Light, Appearance::Dark] {
            let owner = LiveAppearance::new(appearance);
            let queue = PopupCommandQueue::new();

            let mut window = SettingsWindow::new(
                HotkeyConfig::default(),
                SettingsWindowLanguageInputs {
                    selected: Some(lang),
                    automatic: AutomaticLanguage::new(move || lang),
                },
                SettingsWindowThemeInputs {
                    selected: ThemePreference::Automatic,
                    appearance: owner.reader(),
                },
                false,
                false,
                false,
                None,
                &EditorControls::new(queue.producer()),
            );

            let key = "00000000-0000-0000-0000-000000000000";
            window
                .the_run
                .key
                .with_field_mut(|field| field.input.set_text_and_reset_history(key.to_owned()));

            let hotkey = window
                .setting_bindings
                .iter()
                .find_map(|binding| {
                    if let SettingBinding::Hotkey { handle, .. } = binding {
                        Some(handle.clone())
                    } else {
                        None
                    }
                })
                .unwrap();
            let recorded = hotkey.value();
            hotkey.set_recording(true);

            for help in [
                Label::HotkeyInputMonitoringRequired,
                Label::HotkeyAccessibilityRequired,
                Label::HotkeyPermissionRetryHelp,
            ] {
                window.set_hotkey_permission_help(Some(help));
                let (tree, paths) = window
                    .accessibility_tree(
                        resolve(Label::SettingsWindowTitle, lang),
                        &fonts,
                        WIDTH,
                        HEIGHT,
                    )
                    .unwrap()
                    .into_parts();

                assert!(
                    tree.nodes
                        .iter()
                        .any(|(_, node)| node.label() == Some(resolve(help, lang)))
                );

                let (id, button) = tree
                    .nodes
                    .iter()
                    .find(|(_, node)| {
                        node.role() == Role::Button
                            && node.label() == Some(resolve(Label::EnableGlobalHotkeys, lang))
                    })
                    .unwrap();
                let bounds = button.bounds().unwrap();
                assert!(bounds.x1 > bounds.x0 && bounds.y1 > bounds.y0);

                let result = WindowWidget::handle_accessibility_action(
                    &mut window,
                    &paths[id],
                    &ActionRequest {
                        action: Action::Click,
                        target_tree: TreeId::ROOT,
                        target_node: *id,
                        data: None,
                    },
                );

                assert!(matches!(
                    result.message,
                    Some(SettingsWindowCommand::RequestHotkeyAccess)
                ));
                assert_eq!(window.the_run.key.text(), key);
                window.set_hotkey_display_resolver(Some(
                    HotkeyDisplayResolver::new::<SharedTimer>(None),
                ));
                assert_eq!(hotkey.value(), recorded);
                assert!(hotkey.recording());
                window.set_hotkey_permission_help(None);
                assert_eq!(window.the_run.key.text(), key);
                let (tree, _) = window
                    .accessibility_tree(
                        resolve(Label::SettingsWindowTitle, lang),
                        &fonts,
                        WIDTH,
                        HEIGHT,
                    )
                    .unwrap()
                    .into_parts();
                assert!(!tree.nodes.iter().any(
                    |(_, node)| node.label() == Some(resolve(Label::EnableGlobalHotkeys, lang))
                ));
            }
        }
    }
}
