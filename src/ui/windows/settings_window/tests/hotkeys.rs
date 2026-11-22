//! Windowless recording and confirmation of the Settings hotkey draft.
//!
//! Start recording through the row's retained handle. Key dispatch, preview
//! rebuilds and Apply use the real window without registering native shortcuts.

use crate::{
    localization::{self, Label, resolve},
    ui::{
        commands::{MessageDialogKind, SettingsWindowCommand},
        windows::{
            WindowWidget,
            settings_table::SettingBinding,
            settings_window::{SettingsWindow, SettingsWindowAction, tests::window},
        },
    },
};
use livesplit_core::{HotkeyConfig, Lang, hotkey::KeyCode as HotkeyCode};
use livesplit_gui::{
    WindowPresentation,
    input::{ElementState, Key, KeyCode, KeyEvent, KeyLocation, PhysicalKey},
    widgets::Event,
};

#[track_caller]
fn record(window: &mut SettingsWindow, row: usize, code: KeyCode, digit: &str) {
    let SettingBinding::Hotkey { handle, .. } = &window.setting_bindings[row] else {
        panic!("the fixture records a key in a hotkey row");
    };
    handle.set_recording(true);
    let key = Key::Character(digit.into());
    let event = KeyEvent {
        physical_key: PhysicalKey::Code(code),
        logical_key: key.clone(),
        key_without_modifiers: key,
        text: Some(digit.into()),
        text_with_all_modifiers: None,
        location: KeyLocation::Numpad,
        state: ElementState::Pressed,
        repeat: false,
    };
    window.handle_event(Event::KeyboardInput(&event));
    window.handle_event(Event::WindowFocused(false));
}

#[test]
fn duplicate_hotkey_survives_other_controls_and_repeated_apply_until_corrected() {
    let mut window = window(true);
    let original = HotkeyConfig::default();

    // Assign Reset's key to Start/Split, then interact with another control.
    // This runs the same synchronization as clicking outside the recorder.
    record(&mut window, 0, KeyCode::Numpad3, "3");
    window.general_save_on_reset.set(true);
    window.apply_settings_controls();
    window.theme_changed();

    for _ in 0..2 {
        let lang = window.effective_language();
        let Some(SettingsWindowCommand::OpenMessageDialog {
            title,
            description,
            kind: MessageDialogKind::Error,
        }) = window
            .handle_action(SettingsWindowAction::ConfirmClose(lang))
            .message
        else {
            panic!("a duplicate shortcut must keep Settings open and explain the conflict");
        };
        assert_eq!(title, resolve(Label::InvalidHotkeyTitle, lang));
        assert_eq!(
            description,
            resolve(Label::HotkeyAlreadyInUseDescription, lang)
        );
    }

    // Giving Reset the former Start/Split key makes the final set unique.
    record(&mut window, 1, KeyCode::Numpad1, "1");
    let update = window.handle_action(SettingsWindowAction::ConfirmClose(
        window.effective_language(),
    ));
    let Some(SettingsWindowCommand::ApplySettings {
        hotkeys,
        save_on_reset,
        ..
    }) = update.message
    else {
        panic!("the corrected shortcuts can be applied together");
    };
    assert_eq!(
        hotkeys,
        HotkeyConfig {
            split: original.reset,
            reset: original.split,
            ..original
        }
    );
    assert!(save_on_reset);
}

#[test]
fn changing_language_preserves_an_unconfirmed_hotkey() {
    let mut window = window(false);
    record(&mut window, 1, KeyCode::Numpad7, "7");
    window
        .general_language
        .set_selected(localization::dropdown_selected_index(Some(Lang::German)));
    assert!(window.sync_language_preview());

    let update = window.handle_action(SettingsWindowAction::ConfirmClose(
        window.effective_language(),
    ));
    let Some(SettingsWindowCommand::ApplySettings { hotkeys, .. }) = update.message else {
        panic!("a language preview preserves a valid shortcut edit");
    };
    assert_eq!(hotkeys.reset, Some(HotkeyCode::Numpad7.into()));
}
