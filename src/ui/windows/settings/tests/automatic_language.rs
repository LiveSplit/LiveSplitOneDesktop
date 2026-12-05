//! Real settings controls with an injected Automatic-language observation.
//!
//! These CPU fixtures keep the opening and preview optional choices and exercise
//! Apply/Cancel commands without a native window or preference publication.

use crate::{
    localization::{SUPPORTED_LANGUAGES, get_locale_opt, locale},
    storage::config::SettingsPreferences,
    ui::{editor_controls::EditorControls, windows::settings::tests::*},
};
use livesplit_gui::graphics::text::FontMgr;
use std::{cell::Cell, rc::Rc};

#[test]
fn automatic_settings_text_and_apply_cancel_keep_optional_selection_identity() {
    let fonts = FontContext::new(FontMgr::new());

    for &detected in SUPPORTED_LANGUAGES {
        let observations = Rc::new(Cell::new(0));
        let observed = observations.clone();
        let automatic = AutomaticLanguage::new(move || {
            observed.set(observed.get() + 1);
            detected
        });

        let mut window = SettingsWindow::new(
            HotkeyConfig::default(),
            SettingsWindowLanguageInputs {
                selected: Some(Lang::English),
                automatic: automatic.clone(),
            },
            theme_inputs(),
            false,
            false,
            true,
            None,
            &EditorControls::for_tests(),
        );

        assert_eq!(observations.get(), 0);
        window.general_language.set_selected(Some(0));
        assert!(window.sync_language_preview());
        assert!(window.preview_language.is_none());
        assert_eq!(locale(window.effective_language()), locale(detected));

        assert_eq!(
            window.general_language.items(),
            localization::dropdown_items_for(detected)
        );

        assert_eq!(observations.get(), 1);
        let (tree, _) = window
            .accessibility_tree("fixture", &fonts, 520.0, 2000.0)
            .expect("settings lay out using CPU fonts")
            .into_parts();

        assert!(
            tree.nodes
                .iter()
                .any(|(_, node)| node.label() == Some(resolve(Label::GeneralHeading, detected)))
        );

        assert!(matches!(
            window
                .handle_action(SettingsWindowAction::ConfirmClose(detected))
                .message,
            Some(SettingsWindowCommand::ApplySettings(SettingsPreferences {
                lang: None,
                ..
            }))
        ));
        window
            .general_language
            .set_selected(localization::dropdown_selected_index(Some(detected)));
        assert!(window.sync_language_preview());

        match window
            .handle_action(SettingsWindowAction::ConfirmClose(detected))
            .message
        {
            Some(SettingsWindowCommand::ApplySettings(SettingsPreferences {
                lang: selected,
                ..
            })) => {
                assert_eq!(get_locale_opt(selected), Some(locale(detected)))
            }
            _ => panic!("explicit matching language is retained by Apply"),
        }

        assert!(matches!(
            window
                .handle_action(SettingsWindowAction::CancelClose(detected))
                .message,
            Some(SettingsWindowCommand::Close)
        ));
        assert_eq!(get_locale_opt(window.preview_language), Some("en"));

        let reopened = SettingsWindow::new(
            HotkeyConfig::default(),
            SettingsWindowLanguageInputs {
                selected: None,
                automatic,
            },
            theme_inputs(),
            false,
            false,
            true,
            None,
            &EditorControls::for_tests(),
        );

        assert!(reopened.original_language.is_none());
        assert_eq!(locale(reopened.effective_language()), locale(detected));
        assert_eq!(observations.get(), 1);
    }
}
