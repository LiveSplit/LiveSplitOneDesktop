//! Translates keyboard events, validates edited bindings and resolves key names.
//! Core owns native registration and provides the localized binding display.
//! Native hook availability is optional; a missing or poisoned resolver
//! uses core's localized fallback without reading inconsistent native state.

use livesplit_core::{
    HotkeyConfig, HotkeySystem, Lang,
    event::CommandSink,
    hotkey::{Hotkey, KeyCode as HotkeyKeyCode, Modifiers as HotkeyModifiers, display::Binding},
};
use livesplit_gui::input::{
    ElementState, KeyCode as GuiKeyCode, KeyEvent, ModifiersState, PhysicalKey,
};
use std::sync::{Arc, Mutex, Weak};

/// Two different timer actions would receive the same shortcut.
#[derive(Debug)]
pub struct DuplicateBinding;

/// Validate the final bindings together, without modifying the caller's
/// configuration. Each row index must come from core's hotkey description
/// and may appear only once. Rows omitted by the caller keep their bindings.
pub fn apply_bindings(
    mut config: HotkeyConfig,
    rows: impl Iterator<Item = (usize, Option<Hotkey>)> + Clone,
) -> Result<HotkeyConfig, DuplicateBinding> {
    // Core checks each assignment against the other rows. Release the keys
    // being replaced first so moving or swapping them is independent of row
    // order. Only the complete, validated copy can reach the native hook.
    for (index, _) in rows.clone() {
        config
            .set_value(index, None::<Hotkey>.into())
            .expect("clearing a binding cannot introduce a duplicate shortcut");
    }

    for (index, key) in rows {
        config
            .set_value(index, key.into())
            .map_err(|()| DuplicateBinding)?;
    }

    Ok(config)
}

/// Dispatch a saved binding from a focused timer through its existing keyboard
/// command handle. Native registration and window ownership stay outside.
pub fn dispatch_binding(config: HotkeyConfig, hotkey: Hotkey, sink: &impl CommandSink) -> bool {
    if config.split == Some(hotkey) {
        drop(sink.split_or_start());
    } else if config.reset == Some(hotkey) {
        drop(sink.reset(None));
    } else if config.undo == Some(hotkey) {
        drop(sink.undo_split());
    } else if config.skip == Some(hotkey) {
        drop(sink.skip_split());
    } else if config.pause == Some(hotkey) {
        drop(sink.toggle_pause_or_start());
    } else if config.undo_all_pauses == Some(hotkey) {
        drop(sink.undo_all_pauses());
    } else if config.previous_comparison == Some(hotkey) {
        drop(sink.switch_to_previous_comparison());
    } else if config.next_comparison == Some(hotkey) {
        drop(sink.switch_to_next_comparison());
    } else if config.toggle_timing_method == Some(hotkey) {
        drop(sink.toggle_timing_method());
    } else {
        return false;
    }

    true
}

pub fn hotkey_from_key_event(event: &KeyEvent, modifiers: ModifiersState) -> Option<Hotkey> {
    if event.state != ElementState::Pressed || event.repeat {
        return None;
    }

    let PhysicalKey::Code(code) = event.physical_key else {
        return None;
    };

    let key_code = convert_gui_key_code(code)?;
    let mut modifiers = modifiers_from_gui(modifiers);

    match key_code {
        HotkeyKeyCode::ShiftLeft | HotkeyKeyCode::ShiftRight => {
            modifiers.remove(HotkeyModifiers::SHIFT);
        }
        HotkeyKeyCode::ControlLeft | HotkeyKeyCode::ControlRight => {
            modifiers.remove(HotkeyModifiers::CONTROL);
        }
        HotkeyKeyCode::AltLeft | HotkeyKeyCode::AltRight => {
            modifiers.remove(HotkeyModifiers::ALT);
        }
        HotkeyKeyCode::MetaLeft | HotkeyKeyCode::MetaRight => {
            modifiers.remove(HotkeyModifiers::META);
        }
        _ => {}
    }

    Some(Hotkey {
        key_code,
        modifiers,
    })
}

#[derive(Clone)]
pub struct HotkeyDisplayResolver(Arc<dyn Fn(Hotkey, Lang) -> Binding<Lang> + Send + Sync>);

impl HotkeyDisplayResolver {
    pub fn new<S>(system: Option<Weak<Mutex<HotkeySystem<S>>>>) -> Self
    where
        S: CommandSink + Clone + Send + 'static,
    {
        Self(Arc::new(move |hotkey, lang| {
            system.as_ref().and_then(Weak::upgrade).map_or_else(
                || Binding::new(hotkey, lang),
                |system| {
                    system
                        .lock()
                        .expect("hotkey system lock should not be poisoned")
                        .resolve_hotkey(hotkey, lang)
                },
            )
        }))
    }

    /// Resolve native character keys under the hook lock, returning an owned
    /// display value. Formatting happens after the guard is released; modifier
    /// names, separators and fallback labels all remain core's responsibility.
    pub fn resolve(&self, hotkey: Hotkey, lang: Lang) -> Binding<Lang> {
        (self.0)(hotkey, lang)
    }
}

fn modifiers_from_gui(modifiers: ModifiersState) -> HotkeyModifiers {
    let mut result = HotkeyModifiers::empty();

    if modifiers.shift_key() {
        result.insert(HotkeyModifiers::SHIFT);
    }

    if modifiers.control_key() {
        result.insert(HotkeyModifiers::CONTROL);
    }

    if modifiers.alt_key() {
        result.insert(HotkeyModifiers::ALT);
    }

    if modifiers.meta_key() {
        result.insert(HotkeyModifiers::META);
    }

    result
}

fn convert_gui_key_code(code: GuiKeyCode) -> Option<HotkeyKeyCode> {
    macro_rules! same_key_code {
        ($($variant:ident),+ $(,)?) => {
            match code {
                $(GuiKeyCode::$variant => Some(HotkeyKeyCode::$variant),)+
                _ => None,
            }
        };
    }

    same_key_code!(
        Backquote,
        Backslash,
        BracketLeft,
        BracketRight,
        Comma,
        Digit0,
        Digit1,
        Digit2,
        Digit3,
        Digit4,
        Digit5,
        Digit6,
        Digit7,
        Digit8,
        Digit9,
        Equal,
        IntlBackslash,
        IntlRo,
        IntlYen,
        KeyA,
        KeyB,
        KeyC,
        KeyD,
        KeyE,
        KeyF,
        KeyG,
        KeyH,
        KeyI,
        KeyJ,
        KeyK,
        KeyL,
        KeyM,
        KeyN,
        KeyO,
        KeyP,
        KeyQ,
        KeyR,
        KeyS,
        KeyT,
        KeyU,
        KeyV,
        KeyW,
        KeyX,
        KeyY,
        KeyZ,
        Minus,
        Period,
        Quote,
        Semicolon,
        Slash,
        AltLeft,
        AltRight,
        Backspace,
        CapsLock,
        ContextMenu,
        ControlLeft,
        ControlRight,
        Enter,
        MetaLeft,
        MetaRight,
        ShiftLeft,
        ShiftRight,
        Space,
        Tab,
        Convert,
        KanaMode,
        Lang1,
        Lang2,
        Lang3,
        Lang4,
        Lang5,
        NonConvert,
        Delete,
        End,
        Help,
        Home,
        Insert,
        PageDown,
        PageUp,
        ArrowDown,
        ArrowLeft,
        ArrowRight,
        ArrowUp,
        NumLock,
        Numpad0,
        Numpad1,
        Numpad2,
        Numpad3,
        Numpad4,
        Numpad5,
        Numpad6,
        Numpad7,
        Numpad8,
        Numpad9,
        NumpadAdd,
        NumpadBackspace,
        NumpadClear,
        NumpadClearEntry,
        NumpadComma,
        NumpadDecimal,
        NumpadDivide,
        NumpadEnter,
        NumpadEqual,
        NumpadHash,
        NumpadMemoryAdd,
        NumpadMemoryClear,
        NumpadMemoryRecall,
        NumpadMemoryStore,
        NumpadMemorySubtract,
        NumpadMultiply,
        NumpadParenLeft,
        NumpadParenRight,
        NumpadStar,
        NumpadSubtract,
        Escape,
        Fn,
        FnLock,
        PrintScreen,
        ScrollLock,
        Pause,
        BrowserBack,
        BrowserFavorites,
        BrowserForward,
        BrowserHome,
        BrowserRefresh,
        BrowserSearch,
        BrowserStop,
        Eject,
        LaunchApp1,
        LaunchApp2,
        LaunchMail,
        MediaPlayPause,
        MediaSelect,
        MediaStop,
        MediaTrackNext,
        MediaTrackPrevious,
        Power,
        Sleep,
        AudioVolumeDown,
        AudioVolumeMute,
        AudioVolumeUp,
        WakeUp,
        Again,
        Copy,
        Cut,
        Find,
        Open,
        Paste,
        Props,
        Select,
        Undo,
        F1,
        F2,
        F3,
        F4,
        F5,
        F6,
        F7,
        F8,
        F9,
        F10,
        F11,
        F12,
        F13,
        F14,
        F15,
        F16,
        F17,
        F18,
        F19,
        F20,
        F21,
        F22,
        F23,
        F24,
    )
}

#[cfg(test)]
mod binding_tests {
    use crate::timer::hotkeys::apply_bindings;
    use livesplit_core::HotkeyConfig;

    #[test]
    fn swaps_and_moves_preserve_the_other_bindings() {
        let opening = HotkeyConfig::default();
        let split = (0, opening.reset);
        let reset = (1, opening.split);
        let swapped = HotkeyConfig {
            split: opening.reset,
            reset: opening.split,
            ..opening
        };

        for rows in [[split, reset], [reset, split]] {
            assert_eq!(apply_bindings(opening, rows.into_iter()).unwrap(), swapped);
        }

        // A row outside the edit still owns its key until explicitly cleared.
        assert!(apply_bindings(opening, [split].into_iter()).is_err());
        assert_eq!(
            apply_bindings(opening, [split, (1, None)].into_iter()).unwrap(),
            HotkeyConfig {
                reset: None,
                ..swapped
            }
        );
    }
}
