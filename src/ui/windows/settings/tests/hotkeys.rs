//! Windowless recording and confirmation of the Settings hotkey draft.
//!
//! Exercise accessible activation, keyboard capture, preview rebuilds and Apply
//! through the real Settings window without registering native shortcuts.

use crate::{
    localization::{self, Label, resolve},
    storage::config::SettingsPreferences,
    ui::{
        commands::{MessageDialogKind, SettingsWindowCommand},
        settings_table::SettingControl,
        windows::{
            WindowContent, WindowWidget,
            settings::{
                SettingsWindow, SettingsWindowAction,
                tests::{opening, window},
            },
        },
    },
};
use livesplit_core::{
    HotkeyConfig, Lang,
    hotkey::{KeyCode as HotkeyCode, display::Binding},
};
use livesplit_gui::{
    FontContext, WindowPresentation,
    accesskit::{Action, ActionRequest, NodeId, Role, Toggled, TreeId, TreeUpdate},
    graphics::text::FontMgr,
    input::{
        ElementState, Key, KeyCode, KeyEvent, KeyLocation, ModifiersState, NamedKey, PhysicalKey,
    },
    widgets::Event,
};
use std::collections::HashMap;

#[track_caller]
fn record(window: &mut SettingsWindow, row: usize, code: KeyCode, digit: &str) {
    let SettingControl::Hotkey { handle } = &window.setting_bindings[row].control else {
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
    let mut window = window(opening());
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
    let Some(SettingsWindowCommand::ApplySettings(SettingsPreferences {
        hotkeys,
        save_on_reset,
        ..
    })) = update.message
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
    let mut window = window(SettingsPreferences {
        hardware_acceleration: false,
        ..opening()
    });
    record(&mut window, 1, KeyCode::Numpad7, "7");
    window
        .general_language
        .set_selected(localization::dropdown_selected_index(Some(Lang::German)));
    assert!(window.sync_language_preview());

    let update = window.handle_action(SettingsWindowAction::ConfirmClose(
        window.effective_language(),
    ));
    let Some(SettingsWindowCommand::ApplySettings(SettingsPreferences { hotkeys, .. })) =
        update.message
    else {
        panic!("a language preview preserves a valid shortcut edit");
    };
    assert_eq!(hotkeys.reset, Some(HotkeyCode::Numpad7.into()));
}

#[track_caller]
fn recorder_tree(
    window: &mut SettingsWindow,
    fonts: &FontContext,
) -> (TreeUpdate, HashMap<NodeId, Vec<usize>>) {
    // Include the complete form, independently of host display size.
    window
        .accessibility_tree("fixture.settings", fonts, 640.0, 2200.0)
        .unwrap()
        .into_parts()
}

fn key(window: &mut SettingsWindow, code: KeyCode, logical: impl Into<Key>, state: ElementState) {
    let logical = logical.into();
    window.handle_event(Event::KeyboardInput(&KeyEvent {
        physical_key: PhysicalKey::Code(code),
        key_without_modifiers: logical.clone(),
        logical_key: logical,
        text: None,
        text_with_all_modifiers: None,
        location: KeyLocation::Standard,
        state,
        repeat: false,
    }));
}

#[test]
fn an_unassigned_recorder_can_be_focused_armed_changed_and_left_from_the_keyboard() {
    use ElementState::{Pressed, Released};

    let mut window = window(opening());
    let fonts = FontContext::new(FontMgr::new());
    let lang = window.effective_language();
    let settings = window.settings_description();
    let label = settings.fields[0].text.to_string();
    let SettingControl::Hotkey { handle } = &window.setting_bindings[0].control else {
        panic!("expected a hotkey row")
    };
    let handle = handle.clone();
    handle.set_value(None);
    let (tree, paths) = recorder_tree(&mut window, &fonts);
    let (id, node) = tree
        .nodes
        .iter()
        .find(|(_, n)| n.role() == Role::Button && n.label() == Some(&label))
        .unwrap();
    assert_eq!(node.value(), Some(resolve(Label::NotSpecified, lang)));
    let help = format!(
        "{}\n\n{}",
        resolve(Label::HotkeyButtonTooltip, lang),
        settings.fields[0].tooltip
    );
    assert_eq!(node.description(), Some(help.as_str()));
    assert_eq!(node.toggled(), Some(Toggled::False));
    let id = *id;
    let act = |window: &mut SettingsWindow, action| {
        window.handle_accessibility_action(
            &paths[&id],
            &ActionRequest {
                action,
                target_tree: TreeId::ROOT,
                target_node: id,
                data: None,
            },
        )
    };
    act(&mut window, Action::Focus);
    assert_eq!(recorder_tree(&mut window, &fonts).0.focus, id);
    assert!(!handle.recording());

    // Enter's release belongs to activation. The modifier that follows can
    // become a shortcut on its own, or combine with the next physical key.
    key(&mut window, KeyCode::Enter, NamedKey::Enter, Pressed);
    key(&mut window, KeyCode::Enter, NamedKey::Enter, Released);
    assert!(handle.recording());
    assert!(handle.value().is_none());
    key(
        &mut window,
        KeyCode::ControlLeft,
        NamedKey::Control,
        Pressed,
    );
    window.handle_event(Event::ModifiersChanged(ModifiersState::CONTROL));
    key(
        &mut window,
        KeyCode::KeyK,
        Key::Character("k".into()),
        Pressed,
    );
    key(
        &mut window,
        KeyCode::ControlLeft,
        NamedKey::Control,
        Released,
    );
    window.handle_event(Event::ModifiersChanged(ModifiersState::empty()));
    assert!(handle.recording());
    key(
        &mut window,
        KeyCode::KeyK,
        Key::Character("k".into()),
        Released,
    );
    assert!(!handle.recording());
    let binding = "Ctrl + KeyK".parse().unwrap();
    assert_eq!(handle.value(), Some(binding));
    let (tree, _) = recorder_tree(&mut window, &fonts);
    assert_eq!(tree.focus, id);
    let node = &tree.nodes.iter().find(|(n, _)| *n == id).unwrap().1;
    assert_eq!(
        node.value(),
        Some(Binding::new(binding, lang).to_string().as_str())
    );
    assert_eq!(node.toggled(), Some(Toggled::False));

    key(&mut window, KeyCode::Tab, NamedKey::Tab, Pressed);
    let (tree, _) = recorder_tree(&mut window, &fonts);
    let next = &tree.nodes.iter().find(|(n, _)| *n == tree.focus).unwrap().1;
    assert_eq!(next.label(), Some(resolve(Label::ClearHotkey, lang)));
    assert_eq!(next.description(), Some(label.as_str()));

    // Direct activation moves focus back from Clear. Both navigation keys
    // and modifier-only shortcuts remain assignable while the toggle is on.
    for (code, named, expected) in [
        (KeyCode::Tab, NamedKey::Tab, HotkeyCode::Tab),
        (KeyCode::Escape, NamedKey::Escape, HotkeyCode::Escape),
        (KeyCode::ShiftLeft, NamedKey::Shift, HotkeyCode::ShiftLeft),
    ] {
        act(&mut window, Action::Click);
        let (tree, _) = recorder_tree(&mut window, &fonts);
        assert_eq!(tree.focus, id);
        assert_eq!(
            tree.nodes
                .iter()
                .find(|(n, _)| *n == id)
                .unwrap()
                .1
                .toggled(),
            Some(Toggled::True)
        );
        key(&mut window, code, named, Pressed);
        key(&mut window, code, named, Released);
        assert_eq!(handle.value(), Some(expected.into()));
        assert!(!handle.recording());
    }
    act(&mut window, Action::Click);
    act(&mut window, Action::Click);
    assert!(!handle.recording());
    act(&mut window, Action::Click);
    window.handle_event(Event::WindowFocused(false));
    assert!(!handle.recording());
    assert_eq!(handle.value(), Some(HotkeyCode::ShiftLeft.into()));
}
