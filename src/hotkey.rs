//! Translates keyboard events and resolves binding labels without owning input
//! policy. Native hook availability is optional; a missing or poisoned resolver
//! uses stable key names without reading potentially inconsistent native state.

use livesplit_core::{
    HotkeySystem,
    event::CommandSink,
    hotkey::{Hotkey, KeyCode as HotkeyKeyCode, Modifiers as HotkeyModifiers},
};
use livesplit_gui::winit::{
    event::{ElementState, KeyEvent},
    keyboard::{KeyCode as WinitKeyCode, ModifiersState, PhysicalKey},
};
use std::sync::{Arc, Mutex};

pub fn hotkey_from_key_event(event: &KeyEvent, modifiers: ModifiersState) -> Option<Hotkey> {
    if event.state != ElementState::Pressed || event.repeat {
        return None;
    }

    let PhysicalKey::Code(code) = event.physical_key else {
        return None;
    };

    let key_code = convert_winit_key_code(code)?;
    let mut modifiers = modifiers_from_winit(modifiers);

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
pub struct HotkeyDisplayResolver(Arc<dyn Fn(Hotkey) -> String + Send + Sync>);

impl HotkeyDisplayResolver {
    pub fn new<S>(system: Option<Arc<Mutex<HotkeySystem<S>>>>) -> Self
    where
        S: CommandSink + Clone + Send + 'static,
    {
        Self(Arc::new(move |hotkey| {
            let resolved_key = system
                .as_ref()
                .and_then(|system| system.lock().ok())
                .map(|system| system.resolve(hotkey.key_code).into_owned())
                .unwrap_or_else(|| hotkey.key_code.name().to_owned());

            if hotkey.modifiers.is_empty() {
                resolved_key
            } else {
                format!("{} + {resolved_key}", hotkey.modifiers)
            }
        }))
    }

    pub fn resolve(&self, hotkey: Hotkey) -> String {
        (self.0)(hotkey)
    }
}

fn modifiers_from_winit(modifiers: ModifiersState) -> HotkeyModifiers {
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

fn convert_winit_key_code(code: WinitKeyCode) -> Option<HotkeyKeyCode> {
    macro_rules! same_key_code {
        ($($variant:ident),+ $(,)?) => {
            match code {
                $(WinitKeyCode::$variant => Some(HotkeyKeyCode::$variant),)+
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
