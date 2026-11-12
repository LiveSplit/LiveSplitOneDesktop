//! Keyboard layouts: what each key means under the active layout.
//!
//! Windows reports keys as virtual keys and scancodes; the meaning of a key
//! (the character it types, or a named key such as Enter) depends on the
//! layout and the held modifiers. This module owns a cache of that meaning
//! per layout ([`LayoutCache`]), built once per layout with `ToUnicodeEx`, and
//! the mapping of virtual keys that mean the same on every layout. It does not
//! assemble key events from messages; that is the parent module's job.
//!
//! Ported from winit's Windows backend (`winit-win32/src/keyboard_layout.rs`
//! at revision 10a1fdb of https://github.com/CryZe/winit, a fork of
//! https://github.com/rust-windowing/winit), which is licensed under the
//! Apache License, Version 2.0. Changes: the GUI's key types replace
//! winit's, the cache belongs to the event loop instead of a process-wide
//! static, layouts are read without disturbing a pending dead key, and the
//! numpad mapping keeps only the keys it is used for.
//!
//! The Apache 2.0 license text is in `LICENSE-APACHE`.

use crate::{
    diagnostics,
    input::{Key, KeyCode, NamedKey, PhysicalKey},
    platform::win32::keyboard::scancode::physical_key,
};
use smol_str::SmolStr;
use std::{collections::HashMap, panic, thread};
use windows_sys::Win32::{
    System::SystemServices::{LANG_JAPANESE, LANG_KOREAN},
    UI::Input::KeyboardAndMouse::{
        GetKeyboardLayout, HKL, MAPVK_VK_TO_VSC_EX, MapVirtualKeyExW, ToUnicodeEx, VIRTUAL_KEY,
        VK_ADD, VK_CAPITAL, VK_CONTROL, VK_DECIMAL, VK_DIVIDE, VK_LCONTROL, VK_LMENU, VK_LSHIFT,
        VK_MENU, VK_MULTIPLY, VK_NUMPAD0, VK_NUMPAD1, VK_NUMPAD2, VK_NUMPAD3, VK_NUMPAD4,
        VK_NUMPAD5, VK_NUMPAD6, VK_NUMPAD7, VK_NUMPAD8, VK_NUMPAD9, VK_RCONTROL, VK_RMENU,
        VK_RSHIFT, VK_SEPARATOR, VK_SHIFT, VK_SUBTRACT,
    },
};

/// The bit of a keyboard state byte that says the key is down.
pub(crate) const KEY_DOWN: u8 = 0x80;

/// The bit of a keyboard state byte that says a lock key is on.
pub(crate) const KEY_TOGGLED: u8 = 0x01;

/// `ToUnicodeEx` flag that leaves the keyboard state (a pending dead key)
/// untouched, available since Windows 10 version 1607, the backend's minimum.
/// Without it, every dead key read while building a layout would stay
/// pending and compose with the keys read after it. It does not keep a dead
/// key that is already pending from composing with the keys read; see
/// [`read_layout_apart`] for that.
const TO_UNICODE_KEEP_STATE: u32 = 1 << 2;

/// Room for the text one key produces. Layouts produce at most a few code
/// units (ligature keys); Windows truncates anything longer.
const KEY_TEXT_CAPACITY: usize = 8;

/// The numpad keys that produce characters while Num Lock is on.
const NUMPAD_VKEYS: [VIRTUAL_KEY; 16] = [
    VK_NUMPAD0,
    VK_NUMPAD1,
    VK_NUMPAD2,
    VK_NUMPAD3,
    VK_NUMPAD4,
    VK_NUMPAD5,
    VK_NUMPAD6,
    VK_NUMPAD7,
    VK_NUMPAD8,
    VK_NUMPAD9,
    VK_MULTIPLY,
    VK_ADD,
    VK_SEPARATOR,
    VK_SUBTRACT,
    VK_DECIMAL,
    VK_DIVIDE,
];

bitflags::bitflags! {
    /// The modifiers that change which character a key produces. Unlike the
    /// GUI's `ModifiersState`, this includes Caps Lock and leaves out the
    /// Windows key, which never changes a character.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    pub(crate) struct WindowsModifiers: u8 {
        const SHIFT = 1 << 0;
        const CONTROL = 1 << 1;
        const ALT = 1 << 2;
        const CAPS_LOCK = 1 << 3;
    }
}

/// The number of [`WindowsModifiers`] combinations a layout is read in.
const MODIFIER_COMBINATIONS: u8 = 1 << 4;

impl WindowsModifiers {
    /// The modifiers held according to a `GetKeyboardState` snapshot.
    pub(crate) fn active(key_state: &[u8; 256]) -> Self {
        let down = |keys: [VIRTUAL_KEY; 3]| {
            keys.iter()
                .any(|&key| key_state[usize::from(key)] & KEY_DOWN != 0)
        };

        let mut result = Self::empty();
        result.set(Self::SHIFT, down([VK_SHIFT, VK_LSHIFT, VK_RSHIFT]));
        result.set(Self::CONTROL, down([VK_CONTROL, VK_LCONTROL, VK_RCONTROL]));
        result.set(Self::ALT, down([VK_MENU, VK_LMENU, VK_RMENU]));
        result.set(
            Self::CAPS_LOCK,
            key_state[usize::from(VK_CAPITAL)] & KEY_TOGGLED != 0,
        );
        result
    }

    /// Write these modifiers into a keyboard state for `ToUnicodeEx`.
    fn apply_to(self, key_state: &mut [u8; 256]) {
        let mut set = |keys: [VIRTUAL_KEY; 3], on: bool| {
            if on {
                key_state[usize::from(keys[0])] |= KEY_DOWN;
            } else {
                for key in keys {
                    key_state[usize::from(key)] &= !KEY_DOWN;
                }
            }
        };

        set([VK_SHIFT, VK_LSHIFT, VK_RSHIFT], self.contains(Self::SHIFT));
        set(
            [VK_CONTROL, VK_LCONTROL, VK_RCONTROL],
            self.contains(Self::CONTROL),
        );
        set([VK_MENU, VK_LMENU, VK_RMENU], self.contains(Self::ALT));

        if self.contains(Self::CAPS_LOCK) {
            key_state[usize::from(VK_CAPITAL)] |= KEY_TOGGLED;
        } else {
            key_state[usize::from(VK_CAPITAL)] &= !KEY_TOGGLED;
        }
    }

    /// These modifiers without Control, unless Alt is held too: Windows
    /// reports AltGr as Control+Alt, and that combination must stay intact to
    /// look up AltGr characters.
    pub(crate) fn without_control(mut self) -> Self {
        if !self.contains(Self::ALT) {
            self.remove(Self::CONTROL);
        }
        self
    }
}

/// What the keys of one layout mean.
pub(crate) struct Layout {
    /// The layout's handle, as a number: a handle identifies a layout on any
    /// thread, and a plain number lets a layout be built on another thread
    /// (see [`read_layout_apart`]).
    hkl: isize,
    /// Numpad keys while Num Lock is on, by virtual key. Some differ between
    /// locales (the decimal key types "." or ","), and Num Lock is not one of
    /// [`WindowsModifiers`], so they are kept apart instead of doubling
    /// `keys`.
    numlock_on_keys: HashMap<VIRTUAL_KEY, Key>,
    /// The same positions while Num Lock is off (navigation keys), by the
    /// numpad virtual key of the position.
    numlock_off_keys: HashMap<VIRTUAL_KEY, Key>,
    /// Every key's meaning in each modifier state, by physical key.
    keys: HashMap<WindowsModifiers, HashMap<KeyCode, Key>>,
    /// Whether the right Alt key is AltGr, which types extra characters.
    pub(crate) has_alt_graph: bool,
}

impl Layout {
    pub(crate) fn hkl(&self) -> HKL {
        self.hkl as HKL
    }

    /// The meaning of the key with `vkey` and `physical` under `mods`.
    pub(crate) fn key(
        &self,
        mods: WindowsModifiers,
        num_lock_on: bool,
        vkey: VIRTUAL_KEY,
        physical: PhysicalKey,
    ) -> Key {
        // The generic Alt key cannot tell left from right, so AltGr would be
        // lost; it is looked up by its physical key instead. Every other key
        // that means the same on all layouts is taken from the virtual key
        // directly, because `MapVirtualKeyExW` (used to build `keys`) maps
        // some virtual keys to scancodes that differ from the ones key
        // messages carry (left arrow maps to 0x4B, but arrives as 0xE04B).
        if vkey != VK_MENU {
            let key = non_character_key(vkey, self.hkl(), self.has_alt_graph);

            if key != Key::Unidentified {
                return key;
            }
        }

        let numpad = if num_lock_on {
            &self.numlock_on_keys
        } else {
            &self.numlock_off_keys
        };

        if let Some(key) = numpad.get(&vkey) {
            return key.clone();
        }

        if let PhysicalKey::Code(code) = physical
            && let Some(key) = self.keys.get(&mods).and_then(|keys| keys.get(&code))
        {
            return key.clone();
        }

        Key::Unidentified
    }
}

/// The layouts seen so far, by layout handle. Owned by the event loop and
/// used only on its thread.
#[derive(Default)]
pub(crate) struct LayoutCache {
    layouts: HashMap<isize, Layout>,
}

impl LayoutCache {
    /// The thread's active layout, read the first time it is used. Reading a
    /// layout takes about 4,000 `ToUnicodeEx` calls, so it happens once per
    /// layout, on its first key press or layout switch.
    pub(crate) fn current(&mut self) -> &Layout {
        // SAFETY: Queries this thread's active layout; no pointers involved.
        let hkl = unsafe { GetKeyboardLayout(0) };
        self.layouts
            .entry(hkl as isize)
            .or_insert_with(|| read_layout_apart(hkl))
    }
}

/// Read `hkl` on a thread of its own.
///
/// `ToUnicodeEx` composes the key it is asked about with a dead key pending
/// on the calling thread, even with [`TO_UNICODE_KEEP_STATE`], which only
/// keeps that dead key pending afterwards. A layout is read on the first key
/// press after it becomes active, and if that press is a dead key, Windows
/// has already made it pending when the press arrives: read on the UI
/// thread, every character key would be cached composed with it (E as "ê"
/// after `^` on a German layout) for as long as the application runs.
/// Pending dead keys belong to their thread, so a new one has none. A layout
/// is read once, so the cost of the thread is paid once per layout.
fn read_layout_apart(hkl: HKL) -> Layout {
    let raw = hkl as isize;

    thread::scope(|scope| {
        let reader = thread::Builder::new()
            .name("keyboard layout".into())
            .spawn_scoped(scope, move || read_layout(raw as HKL));

        match reader {
            Ok(reader) => reader
                .join()
                .unwrap_or_else(|panic| panic::resume_unwind(panic)),
            Err(error) => {
                // Without a thread, a layout read here is only wrong when a
                // dead key is pending, which is rare; no layout would leave
                // the keyboard without any meaning at all.
                diagnostics::report(format_args!(
                    "[keyboard] Cannot read the keyboard layout on a thread of its own: {error}"
                ));
                read_layout(hkl)
            }
        }
    })
}

/// Whether `hkl`'s primary language is `language`. The low word of a layout
/// handle is its language identifier, whose low ten bits are the primary
/// language.
fn has_language(hkl: HKL, language: u32) -> bool {
    const PRIMARY_LANGUAGE_MASK: usize = 0x3FF;
    (hkl as usize & PRIMARY_LANGUAGE_MASK) as u32 == language
}

fn read_layout(hkl: HKL) -> Layout {
    let mut layout = Layout {
        hkl: hkl as isize,
        numlock_on_keys: HashMap::new(),
        numlock_off_keys: HashMap::new(),
        keys: HashMap::new(),
        has_alt_graph: false,
    };

    // A keyboard state with no key held; modifiers are applied per state.
    let mut key_state = [0u8; 256];

    // With Num Lock off, the numpad's keys report ordinary virtual keys
    // (VK_LEFT for 4). `MapVirtualKeyExW` maps those to scancodes as if Num
    // Lock were off, which finds every non-numpad virtual key that lives on
    // the numpad. Its meaning is recorded under the numpad virtual key of
    // that position.
    for vkey in 0..=u8::MAX {
        let vkey = VIRTUAL_KEY::from(vkey);

        if is_numpad_specific(vkey) {
            continue;
        }

        let Some(PhysicalKey::Code(code)) = scancode_of(vkey, hkl).map(physical_key) else {
            continue;
        };

        let Some(numpad_vkey) = numpad_vkey(code) else {
            continue;
        };

        let key = non_character_key(vkey, hkl, false);

        if key != Key::Unidentified {
            layout.numlock_off_keys.insert(numpad_vkey, key);
        }
    }

    for vkey in NUMPAD_VKEYS {
        let scancode = scancode_of(vkey, hkl).unwrap_or(0);

        if let KeyText::Text(text) = key_text(&key_state, vkey, scancode, hkl) {
            layout.numlock_on_keys.insert(vkey, Key::Character(text));
        }
    }

    for mods in 0..MODIFIER_COMBINATIONS {
        let mods = WindowsModifiers::from_bits_retain(mods);
        mods.apply_to(&mut key_state);
        let mut keys = HashMap::with_capacity(usize::from(u8::MAX) + 1);

        for vkey in 0..=u8::MAX {
            let vkey = VIRTUAL_KEY::from(vkey);

            let Some(scancode) = scancode_of(vkey, hkl) else {
                continue;
            };

            let PhysicalKey::Code(code) = physical_key(scancode) else {
                continue;
            };

            // AltGr is not known yet; right Alt is corrected below.
            let named = non_character_key(vkey, hkl, false);

            if named != Key::Unidentified {
                keys.insert(code, named);
                continue;
            }

            let key = match key_text(&key_state, vkey, scancode, hkl) {
                KeyText::Text(text) => Key::Character(text),
                KeyText::Dead(character) => Key::Dead(character),
                // `ToUnicodeEx` reports nothing for the numpad divide key, so
                // winit fills it in; keep doing so for the same results.
                KeyText::None
                    if code == KeyCode::NumpadDivide
                        && !mods.intersects(WindowsModifiers::CONTROL | WindowsModifiers::ALT) =>
                {
                    Key::Character(SmolStr::new_static("/"))
                }
                KeyText::None => Key::Unidentified,
            };

            // A layout has AltGr when a key types a different character with
            // Control+Alt than without modifiers. The empty state is read
            // first, so its keys are known here.
            if !layout.has_alt_graph
                && mods == WindowsModifiers::CONTROL | WindowsModifiers::ALT
                && let Key::Character(with_alt_graph) = &key
                && let Some(Key::Character(plain)) = layout
                    .keys
                    .get(&WindowsModifiers::empty())
                    .and_then(|keys| keys.get(&code))
            {
                layout.has_alt_graph = with_alt_graph != plain;
            }

            keys.insert(code, key);
        }

        layout.keys.insert(mods, keys);
    }

    if layout.has_alt_graph {
        for keys in layout.keys.values_mut() {
            if let Some(key) = keys.get_mut(&KeyCode::AltRight) {
                *key = Key::Named(NamedKey::AltGraph);
            }
        }
    }

    layout
}

/// The extended scancode of `vkey` in `hkl`, if the key exists there.
pub(crate) fn scancode_of(vkey: VIRTUAL_KEY, hkl: HKL) -> Option<u32> {
    // SAFETY: Pure lookup in the given layout; no pointers involved.
    let scancode = unsafe { MapVirtualKeyExW(u32::from(vkey), MAPVK_VK_TO_VSC_EX, hkl) };
    (scancode != 0).then_some(scancode)
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum KeyText {
    Text(SmolStr),
    /// A dead key, with its spacing character if the layout has one.
    Dead(Option<char>),
    None,
}

/// The text `vkey` types with `key_state`'s modifiers in `hkl`.
fn key_text(key_state: &[u8; 256], vkey: VIRTUAL_KEY, scancode: u32, hkl: HKL) -> KeyText {
    let mut text = [0u16; KEY_TEXT_CAPACITY];

    // SAFETY: The key state has the 256 entries `ToUnicodeEx` reads, and the
    // output buffer is writable for the length passed. The flag keeps the
    // thread's keyboard state (a pending dead key) unchanged.
    let length = unsafe {
        ToUnicodeEx(
            u32::from(vkey),
            scancode,
            key_state.as_ptr(),
            text.as_mut_ptr(),
            text.len() as i32,
            TO_UNICODE_KEEP_STATE,
            hkl,
        )
    };

    match length {
        // A dead key: Windows writes its spacing character where it can.
        length if length < 0 => {
            KeyText::Dead(char::decode_utf16([text[0]]).next().and_then(Result::ok))
        }
        0 => KeyText::None,
        length => {
            let length = (length as usize).min(text.len());

            match String::from_utf16(&text[..length]) {
                Ok(text) => KeyText::Text(SmolStr::new(text)),
                Err(_) => KeyText::None,
            }
        }
    }
}

fn is_numpad_specific(vkey: VIRTUAL_KEY) -> bool {
    NUMPAD_VKEYS.contains(&vkey)
}

/// The virtual key Windows reports for a numpad position while Num Lock is
/// on, for the numpad's character keys.
fn numpad_vkey(code: KeyCode) -> Option<VIRTUAL_KEY> {
    Some(match code {
        KeyCode::Numpad0 => VK_NUMPAD0,
        KeyCode::Numpad1 => VK_NUMPAD1,
        KeyCode::Numpad2 => VK_NUMPAD2,
        KeyCode::Numpad3 => VK_NUMPAD3,
        KeyCode::Numpad4 => VK_NUMPAD4,
        KeyCode::Numpad5 => VK_NUMPAD5,
        KeyCode::Numpad6 => VK_NUMPAD6,
        KeyCode::Numpad7 => VK_NUMPAD7,
        KeyCode::Numpad8 => VK_NUMPAD8,
        KeyCode::Numpad9 => VK_NUMPAD9,
        KeyCode::NumpadMultiply => VK_MULTIPLY,
        KeyCode::NumpadAdd => VK_ADD,
        KeyCode::NumpadComma => VK_SEPARATOR,
        KeyCode::NumpadSubtract => VK_SUBTRACT,
        KeyCode::NumpadDecimal => VK_DECIMAL,
        KeyCode::NumpadDivide => VK_DIVIDE,
        _ => return None,
    })
}

/// The meaning of virtual keys that mean the same on every layout of a
/// language: named keys, and Unidentified for keys whose character depends
/// on the layout (letters, punctuation, the numpad's digits). `hkl` tells the
/// Korean and Japanese meanings of shared virtual-key codes apart.
///
/// The names follow
/// https://developer.mozilla.org/en-US/docs/Web/API/KeyboardEvent/key/Key_Values.
/// The table is winit's; keys it lists explicitly as unidentified are kept to
/// show they were considered.
pub(crate) fn non_character_key(vkey: VIRTUAL_KEY, hkl: HKL, has_alt_graph: bool) -> Key {
    // The table names almost every virtual key, so it imports them all.
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;

    let is_korean = has_language(hkl, LANG_KOREAN);
    let is_japanese = has_language(hkl, LANG_JAPANESE);

    match vkey {
        VK_LBUTTON => Key::Unidentified, // Mouse
        VK_RBUTTON => Key::Unidentified, // Mouse

        // I don't think this can be represented with a Key
        VK_CANCEL => Key::Unidentified,

        VK_MBUTTON => Key::Unidentified,  // Mouse
        VK_XBUTTON1 => Key::Unidentified, // Mouse
        VK_XBUTTON2 => Key::Unidentified, // Mouse
        VK_BACK => Key::Named(NamedKey::Backspace),
        VK_TAB => Key::Named(NamedKey::Tab),
        VK_CLEAR => Key::Named(NamedKey::Clear),
        VK_RETURN => Key::Named(NamedKey::Enter),
        VK_SHIFT => Key::Named(NamedKey::Shift),
        VK_CONTROL => Key::Named(NamedKey::Control),
        VK_MENU => Key::Named(NamedKey::Alt),
        VK_PAUSE => Key::Named(NamedKey::Pause),
        VK_CAPITAL => Key::Named(NamedKey::CapsLock),

        // VK_HANGEUL => Key::Named(NamedKey::HangulMode), // Deprecated in favour of VK_HANGUL

        // VK_HANGUL and VK_KANA are defined as the same constant, therefore
        // we use appropriate conditions to differentiate between them
        VK_HANGUL if is_korean => Key::Named(NamedKey::HangulMode),
        VK_KANA if is_japanese => Key::Named(NamedKey::KanaMode),

        VK_JUNJA => Key::Named(NamedKey::JunjaMode),
        VK_FINAL => Key::Named(NamedKey::FinalMode),

        // VK_HANJA and VK_KANJI are defined as the same constant, therefore
        // we use appropriate conditions to differentiate between them
        VK_HANJA if is_korean => Key::Named(NamedKey::HanjaMode),
        VK_KANJI if is_japanese => Key::Named(NamedKey::KanjiMode),

        VK_ESCAPE => Key::Named(NamedKey::Escape),
        VK_CONVERT => Key::Named(NamedKey::Convert),
        VK_NONCONVERT => Key::Named(NamedKey::NonConvert),
        VK_ACCEPT => Key::Named(NamedKey::Accept),
        VK_MODECHANGE => Key::Named(NamedKey::ModeChange),
        VK_SPACE => Key::Character(" ".into()),
        VK_PRIOR => Key::Named(NamedKey::PageUp),
        VK_NEXT => Key::Named(NamedKey::PageDown),
        VK_END => Key::Named(NamedKey::End),
        VK_HOME => Key::Named(NamedKey::Home),
        VK_LEFT => Key::Named(NamedKey::ArrowLeft),
        VK_UP => Key::Named(NamedKey::ArrowUp),
        VK_RIGHT => Key::Named(NamedKey::ArrowRight),
        VK_DOWN => Key::Named(NamedKey::ArrowDown),
        VK_SELECT => Key::Named(NamedKey::Select),
        VK_PRINT => Key::Named(NamedKey::Print),
        VK_EXECUTE => Key::Named(NamedKey::Execute),
        VK_SNAPSHOT => Key::Named(NamedKey::PrintScreen),
        VK_INSERT => Key::Named(NamedKey::Insert),
        VK_DELETE => Key::Named(NamedKey::Delete),
        VK_HELP => Key::Named(NamedKey::Help),
        VK_LWIN => Key::Named(NamedKey::Meta),
        VK_RWIN => Key::Named(NamedKey::Meta),
        VK_APPS => Key::Named(NamedKey::ContextMenu),
        VK_SLEEP => Key::Named(NamedKey::Standby),

        // Numpad keys produce characters
        VK_NUMPAD0 => Key::Unidentified,
        VK_NUMPAD1 => Key::Unidentified,
        VK_NUMPAD2 => Key::Unidentified,
        VK_NUMPAD3 => Key::Unidentified,
        VK_NUMPAD4 => Key::Unidentified,
        VK_NUMPAD5 => Key::Unidentified,
        VK_NUMPAD6 => Key::Unidentified,
        VK_NUMPAD7 => Key::Unidentified,
        VK_NUMPAD8 => Key::Unidentified,
        VK_NUMPAD9 => Key::Unidentified,
        VK_MULTIPLY => Key::Unidentified,
        VK_ADD => Key::Unidentified,
        VK_SEPARATOR => Key::Unidentified,
        VK_SUBTRACT => Key::Unidentified,
        VK_DECIMAL => Key::Unidentified,
        VK_DIVIDE => Key::Unidentified,

        VK_F1 => Key::Named(NamedKey::F1),
        VK_F2 => Key::Named(NamedKey::F2),
        VK_F3 => Key::Named(NamedKey::F3),
        VK_F4 => Key::Named(NamedKey::F4),
        VK_F5 => Key::Named(NamedKey::F5),
        VK_F6 => Key::Named(NamedKey::F6),
        VK_F7 => Key::Named(NamedKey::F7),
        VK_F8 => Key::Named(NamedKey::F8),
        VK_F9 => Key::Named(NamedKey::F9),
        VK_F10 => Key::Named(NamedKey::F10),
        VK_F11 => Key::Named(NamedKey::F11),
        VK_F12 => Key::Named(NamedKey::F12),
        VK_F13 => Key::Named(NamedKey::F13),
        VK_F14 => Key::Named(NamedKey::F14),
        VK_F15 => Key::Named(NamedKey::F15),
        VK_F16 => Key::Named(NamedKey::F16),
        VK_F17 => Key::Named(NamedKey::F17),
        VK_F18 => Key::Named(NamedKey::F18),
        VK_F19 => Key::Named(NamedKey::F19),
        VK_F20 => Key::Named(NamedKey::F20),
        VK_F21 => Key::Named(NamedKey::F21),
        VK_F22 => Key::Named(NamedKey::F22),
        VK_F23 => Key::Named(NamedKey::F23),
        VK_F24 => Key::Named(NamedKey::F24),
        VK_NAVIGATION_VIEW => Key::Unidentified,
        VK_NAVIGATION_MENU => Key::Unidentified,
        VK_NAVIGATION_UP => Key::Unidentified,
        VK_NAVIGATION_DOWN => Key::Unidentified,
        VK_NAVIGATION_LEFT => Key::Unidentified,
        VK_NAVIGATION_RIGHT => Key::Unidentified,
        VK_NAVIGATION_ACCEPT => Key::Unidentified,
        VK_NAVIGATION_CANCEL => Key::Unidentified,
        VK_NUMLOCK => Key::Named(NamedKey::NumLock),
        VK_SCROLL => Key::Named(NamedKey::ScrollLock),
        VK_OEM_NEC_EQUAL => Key::Unidentified,
        // VK_OEM_FJ_JISHO => Key::Unidentified, // Conflicts with `VK_OEM_NEC_EQUAL`
        VK_OEM_FJ_MASSHOU => Key::Unidentified,
        VK_OEM_FJ_TOUROKU => Key::Unidentified,
        VK_OEM_FJ_LOYA => Key::Unidentified,
        VK_OEM_FJ_ROYA => Key::Unidentified,
        VK_LSHIFT => Key::Named(NamedKey::Shift),
        VK_RSHIFT => Key::Named(NamedKey::Shift),
        VK_LCONTROL => Key::Named(NamedKey::Control),
        VK_RCONTROL => Key::Named(NamedKey::Control),
        VK_LMENU => Key::Named(NamedKey::Alt),
        VK_RMENU => {
            if has_alt_graph {
                Key::Named(NamedKey::AltGraph)
            } else {
                Key::Named(NamedKey::Alt)
            }
        }
        VK_BROWSER_BACK => Key::Named(NamedKey::BrowserBack),
        VK_BROWSER_FORWARD => Key::Named(NamedKey::BrowserForward),
        VK_BROWSER_REFRESH => Key::Named(NamedKey::BrowserRefresh),
        VK_BROWSER_STOP => Key::Named(NamedKey::BrowserStop),
        VK_BROWSER_SEARCH => Key::Named(NamedKey::BrowserSearch),
        VK_BROWSER_FAVORITES => Key::Named(NamedKey::BrowserFavorites),
        VK_BROWSER_HOME => Key::Named(NamedKey::BrowserHome),
        VK_VOLUME_MUTE => Key::Named(NamedKey::AudioVolumeMute),
        VK_VOLUME_DOWN => Key::Named(NamedKey::AudioVolumeDown),
        VK_VOLUME_UP => Key::Named(NamedKey::AudioVolumeUp),
        VK_MEDIA_NEXT_TRACK => Key::Named(NamedKey::MediaTrackNext),
        VK_MEDIA_PREV_TRACK => Key::Named(NamedKey::MediaTrackPrevious),
        VK_MEDIA_STOP => Key::Named(NamedKey::MediaStop),
        VK_MEDIA_PLAY_PAUSE => Key::Named(NamedKey::MediaPlayPause),
        VK_LAUNCH_MAIL => Key::Named(NamedKey::LaunchMail),
        VK_LAUNCH_MEDIA_SELECT => Key::Named(NamedKey::LaunchMediaPlayer),
        VK_LAUNCH_APP1 => Key::Named(NamedKey::LaunchApplication1),
        VK_LAUNCH_APP2 => Key::Named(NamedKey::LaunchApplication2),

        // This function only converts "non-printable"
        VK_OEM_1 => Key::Unidentified,
        VK_OEM_PLUS => Key::Unidentified,
        VK_OEM_COMMA => Key::Unidentified,
        VK_OEM_MINUS => Key::Unidentified,
        VK_OEM_PERIOD => Key::Unidentified,
        VK_OEM_2 => Key::Unidentified,
        VK_OEM_3 => Key::Unidentified,

        VK_GAMEPAD_A => Key::Unidentified,
        VK_GAMEPAD_B => Key::Unidentified,
        VK_GAMEPAD_X => Key::Unidentified,
        VK_GAMEPAD_Y => Key::Unidentified,
        VK_GAMEPAD_RIGHT_SHOULDER => Key::Unidentified,
        VK_GAMEPAD_LEFT_SHOULDER => Key::Unidentified,
        VK_GAMEPAD_LEFT_TRIGGER => Key::Unidentified,
        VK_GAMEPAD_RIGHT_TRIGGER => Key::Unidentified,
        VK_GAMEPAD_DPAD_UP => Key::Unidentified,
        VK_GAMEPAD_DPAD_DOWN => Key::Unidentified,
        VK_GAMEPAD_DPAD_LEFT => Key::Unidentified,
        VK_GAMEPAD_DPAD_RIGHT => Key::Unidentified,
        VK_GAMEPAD_MENU => Key::Unidentified,
        VK_GAMEPAD_VIEW => Key::Unidentified,
        VK_GAMEPAD_LEFT_THUMBSTICK_BUTTON => Key::Unidentified,
        VK_GAMEPAD_RIGHT_THUMBSTICK_BUTTON => Key::Unidentified,
        VK_GAMEPAD_LEFT_THUMBSTICK_UP => Key::Unidentified,
        VK_GAMEPAD_LEFT_THUMBSTICK_DOWN => Key::Unidentified,
        VK_GAMEPAD_LEFT_THUMBSTICK_RIGHT => Key::Unidentified,
        VK_GAMEPAD_LEFT_THUMBSTICK_LEFT => Key::Unidentified,
        VK_GAMEPAD_RIGHT_THUMBSTICK_UP => Key::Unidentified,
        VK_GAMEPAD_RIGHT_THUMBSTICK_DOWN => Key::Unidentified,
        VK_GAMEPAD_RIGHT_THUMBSTICK_RIGHT => Key::Unidentified,
        VK_GAMEPAD_RIGHT_THUMBSTICK_LEFT => Key::Unidentified,

        // This function only converts "non-printable"
        VK_OEM_4 => Key::Unidentified,
        VK_OEM_5 => Key::Unidentified,
        VK_OEM_6 => Key::Unidentified,
        VK_OEM_7 => Key::Unidentified,
        VK_OEM_8 => Key::Unidentified,
        VK_OEM_AX => Key::Unidentified,
        VK_OEM_102 => Key::Unidentified,

        VK_ICO_HELP => Key::Unidentified,
        VK_ICO_00 => Key::Unidentified,

        VK_PROCESSKEY => Key::Named(NamedKey::Process),

        VK_ICO_CLEAR => Key::Unidentified,
        VK_PACKET => Key::Unidentified,
        VK_OEM_RESET => Key::Unidentified,
        VK_OEM_JUMP => Key::Unidentified,
        VK_OEM_PA1 => Key::Unidentified,
        VK_OEM_PA2 => Key::Unidentified,
        VK_OEM_PA3 => Key::Unidentified,
        VK_OEM_WSCTRL => Key::Unidentified,
        VK_OEM_CUSEL => Key::Unidentified,

        VK_OEM_ATTN => Key::Named(NamedKey::Attn),
        VK_OEM_FINISH => {
            if is_japanese {
                Key::Named(NamedKey::Katakana)
            } else {
                // This matches IE and Firefox behaviour according to
                // https://developer.mozilla.org/en-US/docs/Web/API/KeyboardEvent/key/Key_Values
                // At the time of writing, there is no `NamedKey::Finish` variant as
                // Finish is not mentioned at https://w3c.github.io/uievents-key/
                // Also see: https://github.com/pyfisch/keyboard-types/issues/9
                Key::Unidentified
            }
        }
        VK_OEM_COPY => Key::Named(NamedKey::Copy),
        VK_OEM_AUTO => Key::Named(NamedKey::Hankaku),
        VK_OEM_ENLW => Key::Named(NamedKey::Zenkaku),
        VK_OEM_BACKTAB => Key::Named(NamedKey::Romaji),
        VK_ATTN => Key::Named(NamedKey::KanaMode),
        VK_CRSEL => Key::Named(NamedKey::CrSel),
        VK_EXSEL => Key::Named(NamedKey::ExSel),
        VK_EREOF => Key::Named(NamedKey::EraseEof),
        VK_PLAY => Key::Named(NamedKey::Play),
        VK_ZOOM => Key::Named(NamedKey::ZoomToggle),
        VK_NONAME => Key::Unidentified,
        VK_PA1 => Key::Unidentified,
        VK_OEM_CLEAR => Key::Named(NamedKey::Clear),
        _ => Key::Unidentified,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pending_dead_key_neither_changes_a_new_layout_nor_is_lost() {
        // Windows' dead keys are per thread; a fresh one starts without any.
        thread::spawn(|| {
            // SAFETY: Queries this thread's active layout.
            let hkl = unsafe { GetKeyboardLayout(0) };
            let unshifted = [0u8; 256];

            // The layout's first dead key without modifiers. Layouts without
            // one (US English) cannot have one pending, so there is nothing
            // to check.
            let Some((dead_vkey, dead_scancode)) = (0..=u8::MAX).find_map(|vkey| {
                let vkey = VIRTUAL_KEY::from(vkey);
                let scancode = scancode_of(vkey, hkl)?;
                matches!(key_text(&unshifted, vkey, scancode, hkl), KeyText::Dead(_))
                    .then_some((vkey, scancode))
            }) else {
                return;
            };

            let reference = read_layout(hkl);
            let mut output = [0u16; KEY_TEXT_CAPACITY];

            // Press the dead key the way TranslateMessage does, which leaves
            // it pending on this thread.
            // SAFETY: The key state has 256 entries and the output buffer
            // the length passed.
            let pending = unsafe {
                ToUnicodeEx(
                    u32::from(dead_vkey),
                    dead_scancode,
                    unshifted.as_ptr(),
                    output.as_mut_ptr(),
                    output.len() as i32,
                    0,
                    hkl,
                )
            };
            assert!(pending < 0, "the dead key is pending");

            let mut cache = LayoutCache::default();
            let layout = cache.current();

            for (mods, keys) in &reference.keys {
                for (code, key) in keys {
                    let cached = layout.keys.get(mods).and_then(|keys| keys.get(code));
                    assert_eq!(cached, Some(key), "{mods:?} {code:?}");
                }
            }

            // The user's dead key still composes with the next key.
            let space = scancode_of(VK_SPACE, hkl).unwrap_or(0);
            // SAFETY: As above.
            let typed = unsafe {
                ToUnicodeEx(
                    u32::from(VK_SPACE),
                    space,
                    unshifted.as_ptr(),
                    output.as_mut_ptr(),
                    output.len() as i32,
                    0,
                    hkl,
                )
            };
            assert!(typed > 0);
            assert_ne!(&output[..typed as usize], &[u16::from(b' ')]);
        })
        .join()
        .unwrap_or_else(|panic| panic::resume_unwind(panic));
    }
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_HANGUL, VK_KANA, VK_OEM_1, VK_SPACE};

    // Layout handles carry their language in the low word: US English,
    // Korean and Japanese.
    const ENGLISH: HKL = 0x0409_0409 as HKL;
    const KOREAN: HKL = 0x0412_0412 as HKL;
    const JAPANESE: HKL = 0x0411_0411 as HKL;

    #[test]
    fn modifiers_follow_either_side_and_caps_lock_is_a_toggle() {
        let mut state = [0u8; 256];
        state[usize::from(VK_RSHIFT)] = KEY_DOWN;
        state[usize::from(VK_LMENU)] = KEY_DOWN;
        state[usize::from(VK_CAPITAL)] = KEY_TOGGLED;
        assert_eq!(
            WindowsModifiers::active(&state),
            WindowsModifiers::SHIFT | WindowsModifiers::ALT | WindowsModifiers::CAPS_LOCK
        );

        // Holding Caps Lock without it being on does not count.
        state[usize::from(VK_CAPITAL)] = KEY_DOWN;
        assert!(!WindowsModifiers::active(&state).contains(WindowsModifiers::CAPS_LOCK));
    }

    #[test]
    fn applied_modifiers_read_back_and_clear_both_sides() {
        let mut state = [0u8; 256];
        state[usize::from(VK_LCONTROL)] = KEY_DOWN;

        for mods in 0..MODIFIER_COMBINATIONS {
            let mods = WindowsModifiers::from_bits_retain(mods);
            mods.apply_to(&mut state);
            assert_eq!(WindowsModifiers::active(&state), mods);
        }
    }

    #[test]
    fn control_is_dropped_only_without_alt() {
        let control = WindowsModifiers::CONTROL | WindowsModifiers::SHIFT;
        assert_eq!(control.without_control(), WindowsModifiers::SHIFT);

        let alt_graph = WindowsModifiers::CONTROL | WindowsModifiers::ALT;
        assert_eq!(alt_graph.without_control(), alt_graph);
    }

    #[test]
    fn shared_codes_take_the_layout_language() {
        assert_eq!(
            non_character_key(VK_HANGUL, KOREAN, false),
            Key::Named(NamedKey::HangulMode)
        );
        assert_eq!(
            non_character_key(VK_KANA, JAPANESE, false),
            Key::Named(NamedKey::KanaMode)
        );
        assert_eq!(
            non_character_key(VK_KANA, ENGLISH, false),
            Key::Unidentified
        );
    }

    #[test]
    fn right_alt_is_alt_graph_only_on_layouts_with_it() {
        assert_eq!(
            non_character_key(VK_RMENU, ENGLISH, true),
            Key::Named(NamedKey::AltGraph)
        );
        assert_eq!(
            non_character_key(VK_RMENU, ENGLISH, false),
            Key::Named(NamedKey::Alt)
        );
        // Characters depend on the layout; space is the same everywhere.
        assert_eq!(
            non_character_key(VK_OEM_1, ENGLISH, false),
            Key::Unidentified
        );
        assert_eq!(
            non_character_key(VK_SPACE, ENGLISH, false),
            Key::Character(" ".into())
        );
    }
}
