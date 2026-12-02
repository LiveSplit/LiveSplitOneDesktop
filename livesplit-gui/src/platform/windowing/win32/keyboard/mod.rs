//! Keyboard messages to key events.
//!
//! One key event combines information Windows spreads over several messages:
//! a key press is one `WM_KEYDOWN` (or `WM_SYSKEYDOWN` while Alt is held),
//! then at most one `WM_DEADCHAR` and any number of `WM_CHAR`s carrying the
//! UTF-16 text it typed. [`Keyboard`] collects them per window and completes
//! the event when the next queued message no longer belongs to it, which it
//! learns by peeking at the queue. A release is a single `WM_KEYUP`.
//!
//! This module owns that assembly, the physical-key and layout lookups
//! (`scancode`, `layout`) and the order of events across reentrant assembly
//! (`pending`). TSF owns compositions. The assembler filters keys marked as
//! processed by the IME before the runner receives ordinary keyboard events.
//!
//! No events are synthesized when focus changes. winit reported held keys as
//! synthetic presses and releases on focus changes, which the runner dropped;
//! this backend never produces them.
//!
//! Ported from winit's Windows backend (`KeyEventBuilder` in
//! `winit-win32/src/keyboard.rs` at revision 10a1fdb of
//! https://github.com/CryZe/winit, a fork of
//! https://github.com/rust-windowing/winit), which is licensed under the
//! Apache License, Version 2.0. Changes: the GUI's key types replace
//! winit's, single-threaded cells replace mutexes, the layout cache belongs
//! to the event loop, and focus changes synthesize nothing.
//!
//! The Apache 2.0 license text is in `LICENSE-APACHE`.

pub(crate) mod modifiers;

mod layout;
mod pending;
mod scancode;

pub(crate) use layout::LayoutCache;

use crate::{
    interaction::events::{ElementState, Key, KeyEvent, KeyLocation, NamedKey, PhysicalKey},
    text::boundaries::graphemes,
};
use layout::{KEY_TOGGLED, Layout, WindowsModifiers, scancode_of};
use pending::PendingEvents;
use scancode::{EXTENDED_SCANCODE, RIGHT_ALT_SCANCODE, location, physical_key};
use smol_str::SmolStr;
use std::{cell::RefCell, mem};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    UI::{
        Input::KeyboardAndMouse::{
            GetKeyboardState, VIRTUAL_KEY, VK_ESCAPE, VK_F4, VK_NUMLOCK, VK_PROCESSKEY,
        },
        WindowsAndMessaging::{
            MSG, PM_NOREMOVE, PeekMessageW, WM_CHAR, WM_DEADCHAR, WM_KEYDOWN, WM_KEYFIRST,
            WM_KEYLAST, WM_KEYUP, WM_SYSCHAR, WM_SYSDEADCHAR, WM_SYSKEYDOWN, WM_SYSKEYUP,
        },
    },
};

/// Code units of text a key press usually produces, reserved up front so
/// typing allocates once per key.
const TYPICAL_TEXT_UNITS: usize = 8;

/// An assembled event, and whether an input-method composition owns it (it
/// is then dropped instead of delivered).
struct Assembled {
    event: KeyEvent,
    owned_by_composition: bool,
}

/// One window's key assembly state. Only used on the UI thread.
#[derive(Default)]
pub(crate) struct Keyboard {
    /// A press waiting for its character messages.
    partial: RefCell<Option<PartialKey>>,
    // A processor-owned keydown can have an ordinary matching keyup. Windows
    // reports the original scancode in both messages, even after conversion.
    processed: RefCell<std::collections::BTreeSet<(u8, bool, u16)>>,
    pending: PendingEvents<Assembled>,
}

/// What assembling a message produced.
pub(crate) struct Outcome {
    /// Whether the message was consumed, so default processing must not see
    /// it.
    pub(crate) handled: bool,
    /// The events now complete, in order.
    pub(crate) events: Vec<KeyEvent>,
}

impl Outcome {
    fn unhandled() -> Self {
        Self {
            handled: false,
            events: Vec::new(),
        }
    }

    fn handled(events: Vec<Assembled>) -> Self {
        Self {
            handled: true,
            events: events
                .into_iter()
                .filter(|assembled| !assembled.owned_by_composition)
                .map(|assembled| assembled.event)
                .collect(),
        }
    }
}

/// Whether `message` is one this module assembles.
pub(crate) fn is_keyboard_message(message: u32) -> bool {
    matches!(
        message,
        WM_KEYDOWN
            | WM_SYSKEYDOWN
            | WM_KEYUP
            | WM_SYSKEYUP
            | WM_CHAR
            | WM_SYSCHAR
            | WM_DEADCHAR
            | WM_SYSDEADCHAR
    )
}

impl Keyboard {
    pub(crate) fn clear_processed_keys(&self) {
        self.processed.borrow_mut().clear();
    }

    fn processed_key(
        &self,
        vkey: u16,
        fields: &KeyFields,
        state: ElementState,
        composition_escape: bool,
    ) -> bool {
        let key = (
            fields.scancode,
            fields.extended,
            if fields.scancode == 0 { vkey } else { 0 },
        );
        let mut processed = self.processed.borrow_mut();
        if state == ElementState::Pressed
            && (vkey == VK_PROCESSKEY
                || composition_escape
                || (vkey == VK_ESCAPE && fields.repeat && processed.contains(&key)))
        {
            processed.insert(key);
            return true;
        }
        let was_processed = processed.remove(&key);
        state == ElementState::Released && was_processed
    }

    /// Assemble a keyboard message for `hwnd`.
    ///
    /// TSF consumes keys before ordinary dispatch. VK_PROCESSKEY and its
    /// matching release can still reach the window during native translation.
    pub(crate) fn assemble(
        &self,
        layouts: &RefCell<LayoutCache>,
        hwnd: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        composition_escape: bool,
    ) -> Outcome {
        match message {
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                let vkey = wparam as VIRTUAL_KEY;

                // Default processing closes the window on Alt+F4; the runner
                // sees the close request instead of the key.
                if message == WM_SYSKEYDOWN && vkey == VK_F4 {
                    return Outcome::unhandled();
                }

                let token = self.pending.start();
                let fields = KeyFields::new(lparam);

                // Peeking can finish a composition before this key's
                // characters arrive, so its ownership is decided first and
                // carried with the key.
                let owned =
                    self.processed_key(vkey, &fields, ElementState::Pressed, composition_escape);
                let next = next_key_message(hwnd);

                let (key, fake) = {
                    let mut layouts = layouts.borrow_mut();
                    let layout = layouts.current();
                    let key = PartialKey::from_message(
                        vkey,
                        fields,
                        ElementState::Pressed,
                        layout,
                        owned,
                    );
                    let fake = next.is_some_and(|next| is_fake_control(&key, &next, layout));
                    (key, fake)
                };

                *self.partial.borrow_mut() = None;

                let events = match next {
                    // Characters follow; the event completes with them.
                    Some(next) if !is_key_transition(next.message) => {
                        *self.partial.borrow_mut() = Some(key);
                        self.pending.abandon(token)
                    }
                    _ if fake => self.pending.abandon(token),
                    _ => self.pending.complete(token, key.finish()),
                };

                Outcome::handled(events)
            }
            WM_DEADCHAR | WM_SYSDEADCHAR => {
                let token = self.pending.start();

                // A dead key types nothing yet; its character composes with
                // the next key, so the press is complete.
                let partial = self.partial.borrow_mut().take();
                let events = match partial {
                    Some(key) => self.pending.complete(token, key.finish()),
                    None => self.pending.abandon(token),
                };

                Outcome::handled(events)
            }
            WM_CHAR | WM_SYSCHAR => {
                {
                    let mut partial = self.partial.borrow_mut();

                    // Leave independent characters to the focused text client.
                    // They must not synthesize a shortcut or a physical key.
                    let Some(key) = partial.as_mut() else {
                        return Outcome::unhandled();
                    };

                    push_character(&mut key.units, wparam);
                }

                let token = self.pending.start();
                let next = next_key_message(hwnd);

                if next.is_some_and(|next| matches!(next.message, WM_CHAR | WM_SYSCHAR)) {
                    return Outcome::handled(self.pending.abandon(token));
                }

                let Some(mut key) = self.partial.borrow_mut().take() else {
                    // A nested call completed the press meanwhile.
                    return Outcome::handled(self.pending.abandon(token));
                };

                key.text = text_without_control(&key, layouts);
                Outcome::handled(self.pending.complete(token, key.finish()))
            }
            WM_KEYUP | WM_SYSKEYUP => {
                let token = self.pending.start();
                let vkey = wparam as VIRTUAL_KEY;
                let fields = KeyFields::new(lparam);
                let owned = self.processed_key(vkey, &fields, ElementState::Released, false);
                let key = PartialKey::from_message(
                    vkey,
                    fields,
                    ElementState::Released,
                    layouts.borrow_mut().current(),
                    owned,
                );
                let next = next_key_message(hwnd);
                let fake = next.is_some_and(|next| {
                    is_fake_control(&key, &next, layouts.borrow_mut().current())
                });

                let events = if fake {
                    self.pending.abandon(token)
                } else {
                    self.pending.complete(token, key.finish())
                };

                Outcome::handled(events)
            }
            _ => Outcome::unhandled(),
        }
    }
}

/// The text a press typed, without Control. With Control held, Windows'
/// characters are control codes (Ctrl+A is U+0001); the event's `text`
/// carries what the key types without Control instead, looked up in the
/// layout. Without Control, the characters already include a dead key that
/// composed with this one, so they are used as they are.
fn text_without_control(key: &PartialKey, layouts: &RefCell<LayoutCache>) -> Text {
    let key_state = keyboard_state();
    let mods = WindowsModifiers::active(&key_state);
    let mut layouts = layouts.borrow_mut();
    let layout = layouts.current();

    // On AltGr layouts, Control+Alt is AltGr, not Control.
    let control = if layout.has_alt_graph {
        mods.contains(WindowsModifiers::CONTROL) && !mods.contains(WindowsModifiers::ALT)
    } else {
        mods.contains(WindowsModifiers::CONTROL)
    };

    if !control {
        return Text::Units(key.units.clone());
    }

    let num_lock = key_state[usize::from(VK_NUMLOCK)] & KEY_TOGGLED != 0;
    let without_control = layout.key(mods.without_control(), num_lock, key.vkey, key.physical);
    Text::Fixed(typed_text(&without_control).map(SmolStr::new))
}

/// The text a key types on its own: its character, or the control character
/// of Enter, Backspace, Tab and Escape.
fn typed_text(key: &Key) -> Option<&str> {
    match key {
        Key::Named(NamedKey::Enter) => Some("\r"),
        Key::Named(NamedKey::Backspace) => Some("\x08"),
        Key::Named(NamedKey::Tab) => Some("\t"),
        Key::Named(NamedKey::Escape) => Some("\x1b"),
        Key::Character(text) => Some(text),
        _ => None,
    }
}

/// Append a `WM_CHAR` character to `units`. Windows sends characters outside
/// the Basic Multilingual Plane as two messages with one surrogate each, or
/// (from some sources) as one message with the whole code point.
fn push_character(units: &mut Vec<u16>, wparam: WPARAM) {
    const SURROGATES: std::ops::RangeInclusive<WPARAM> = 0xD800..=0xDFFF;

    if SURROGATES.contains(&wparam) {
        units.push(wparam as u16);
    } else if let Some(character) = char::from_u32(wparam as u32) {
        let mut buffer = [0; 2];
        units.extend_from_slice(character.encode_utf16(&mut buffer));
    }
}

/// The text of a key event, as Windows reported it or as looked up.
enum Text {
    /// UTF-16 from character messages.
    Units(Vec<u16>),
    Fixed(Option<SmolStr>),
}

/// The logical key, possibly decided by the text the press produces.
enum Logical {
    /// The typed character, so a dead key that composed with this press
    /// shows in the key (`^` then `e` is "ê"). If the dead key did not
    /// compose and both characters were typed, the key alone.
    TextOr(Key),
    This(Key),
}

/// A key event while its messages are collected.
struct PartialKey {
    vkey: VIRTUAL_KEY,
    state: ElementState,
    repeat: bool,
    physical: PhysicalKey,
    location: KeyLocation,
    logical: Logical,
    key_without_modifiers: Key,
    /// The press's characters with every modifier, Control included.
    units: Vec<u16>,
    text: Text,
    /// Whether the composition owned the original message. Decided when the
    /// key arrived, not when the event completes, which may be after the
    /// composition ended.
    owned_by_composition: bool,
}

impl PartialKey {
    fn from_message(
        vkey: VIRTUAL_KEY,
        fields: KeyFields,
        state: ElementState,
        layout: &Layout,
        owned_by_composition: bool,
    ) -> Self {
        let scancode = if fields.scancode == 0 {
            // Some devices (often media keys) report a virtual key without a
            // scancode; derive it from the virtual key.
            scancode_of(vkey, layout.hkl()).unwrap_or(0)
        } else {
            u32::from(fields.scancode)
                | if fields.extended {
                    EXTENDED_SCANCODE
                } else {
                    0
                }
        };
        let physical = physical_key(scancode);
        let location = location(scancode, layout.hkl());

        let key_state = keyboard_state();
        let mods = WindowsModifiers::active(&key_state);
        let num_lock = key_state[usize::from(VK_NUMLOCK)] & KEY_TOGGLED != 0;

        // Windows turns Ctrl+NumLock into Pause and Ctrl+Pause into NumLock.
        // The key code still names the real key; report its own meaning, as
        // other platforms do. See Raymond Chen, "Why does Ctrl+ScrollLock
        // cancel dialogs?":
        // https://devblogs.microsoft.com/oldnewthing/20080211-00/?p=23503
        let own_meaning = if mods.contains(WindowsModifiers::CONTROL) {
            match physical {
                PhysicalKey::Code(crate::interaction::events::KeyCode::NumLock) => {
                    Some(Key::Named(NamedKey::NumLock))
                }
                PhysicalKey::Code(crate::interaction::events::KeyCode::Pause) => {
                    Some(Key::Named(NamedKey::Pause))
                }
                _ => None,
            }
        } else {
            None
        };

        let preliminary = layout.key(mods.without_control(), num_lock, vkey, physical);
        // Space keeps its layout meaning rather than its text, as in winit.
        let types_character = matches!(&preliminary, Key::Character(text) if text != " ");

        let logical = match own_meaning.clone() {
            Some(key) => Logical::This(key),
            None if state == ElementState::Pressed
                && types_character
                && !mods.contains(WindowsModifiers::CONTROL) =>
            {
                Logical::TextOr(preliminary)
            }
            None => Logical::This(preliminary),
        };

        let key_without_modifiers = own_meaning.unwrap_or_else(|| {
            match layout.key(WindowsModifiers::empty(), false, vkey, physical) {
                // Shortcuts match on this key, and one layout's dead key is
                // another's plain character (the apostrophe on US
                // International and US), so dead keys count as their
                // character here.
                Key::Dead(Some(character)) => {
                    let mut buffer = [0; 4];
                    Key::Character(SmolStr::new(character.encode_utf8(&mut buffer)))
                }
                Key::Dead(None) => Key::Unidentified,
                key => key,
            }
        });

        Self {
            vkey,
            state,
            repeat: fields.repeat,
            physical,
            location,
            logical,
            key_without_modifiers,
            units: Vec::with_capacity(TYPICAL_TEXT_UNITS),
            text: Text::Units(Vec::new()),
            owned_by_composition,
        }
    }

    fn finish(self) -> Assembled {
        let text_with_all_modifiers = utf16_text(&self.units);
        let text = match self.text {
            Text::Units(units) => utf16_text(&units),
            Text::Fixed(text) => text,
        };

        let logical_key = match self.logical {
            Logical::TextOr(fallback) => match &text {
                // Several user-perceived characters: the dead key did not
                // compose, and its character was typed before this one.
                Some(text) if graphemes(text).nth(1).is_some() => fallback,
                Some(text) => Key::Character(text.clone()),
                None => Key::Unidentified,
            },
            Logical::This(key) => key,
        };

        Assembled {
            event: KeyEvent {
                physical_key: self.physical,
                logical_key,
                text,
                location: self.location,
                state: self.state,
                repeat: self.repeat,
                text_with_all_modifiers,
                key_without_modifiers: self.key_without_modifiers,
            },
            owned_by_composition: self.owned_by_composition,
        }
    }
}

fn utf16_text(units: &[u16]) -> Option<SmolStr> {
    if units.is_empty() {
        return None;
    }

    String::from_utf16(units).ok().map(SmolStr::new)
}

/// The parts of a key message's `lParam` this module reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct KeyFields {
    scancode: u8,
    extended: bool,
    /// Whether this press repeats a held key: the previous key state and the
    /// transition state differ.
    repeat: bool,
}

impl KeyFields {
    fn new(lparam: LPARAM) -> Self {
        let previous_down = (lparam >> 30) & 1;
        let releasing = (lparam >> 31) & 1;

        Self {
            scancode: ((lparam >> 16) & 0xFF) as u8,
            extended: (lparam >> 24) & 1 != 0,
            repeat: previous_down ^ releasing != 0,
        }
    }
}

/// Whether `message` presses or releases a key (rather than carrying a
/// character).
fn is_key_transition(message: u32) -> bool {
    matches!(message, WM_KEYDOWN | WM_SYSKEYDOWN | WM_KEYUP | WM_SYSKEYUP)
}

/// Whether `key` is the Control press or release Windows invents before an
/// AltGr one: AltGr is Control+Alt to Windows, so on AltGr layouts each right
/// Alt transition is preceded by a fake left Control transition. Recognizing
/// it needs the next message, which is the right Alt's.
fn is_fake_control(key: &PartialKey, next: &MSG, layout: &Layout) -> bool {
    let control = matches!(key.logical, Logical::This(Key::Named(NamedKey::Control)));
    let next = KeyFields::new(next.lParam);
    let next_scancode =
        u32::from(next.scancode) | if next.extended { EXTENDED_SCANCODE } else { 0 };

    layout.has_alt_graph && control && next_scancode == RIGHT_ALT_SCANCODE
}

/// The next keyboard message queued for `hwnd`, without removing it.
///
/// Peeking lets Windows deliver sent messages to the window procedure first,
/// so the caller must hold no borrow the procedure could need.
fn next_key_message(hwnd: HWND) -> Option<MSG> {
    // SAFETY: MSG is plain data that PeekMessageW fills before use.
    let mut message: MSG = unsafe { mem::zeroed() };

    // SAFETY: Peeks this thread's queue for its own window into a local
    // message, leaving the message queued.
    let found =
        unsafe { PeekMessageW(&mut message, hwnd, WM_KEYFIRST, WM_KEYLAST, PM_NOREMOVE) } != 0;
    found.then_some(message)
}

/// The keyboard state as of the message being handled (not the hardware's
/// state now).
fn keyboard_state() -> [u8; 256] {
    let mut state = [0; 256];

    // SAFETY: Writes exactly 256 bytes into the local array. On failure the
    // array stays zeroed, which reads as no key held.
    unsafe { GetKeyboardState(state.as_mut_ptr()) };
    state
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{panic, ptr, thread};
    use windows_sys::Win32::{
        System::Threading::GetCurrentThreadId,
        UI::{
            Input::KeyboardAndMouse::{SetKeyboardState, VK_A},
            WindowsAndMessaging::{PM_REMOVE, PostThreadMessageW},
        },
    };

    #[test]
    fn key_fields_read_scancode_extension_and_repeat() {
        // A first press of right Control: scancode 0x1D, extended, previous
        // state up.
        let first = (0x1D << 16) | (1 << 24) | 1;
        assert_eq!(
            KeyFields::new(first),
            KeyFields {
                scancode: 0x1D,
                extended: true,
                repeat: false,
            }
        );

        // An auto-repeated press: previously down, not releasing.
        let repeat = (0x1E << 16) | (1 << 30) | 1;
        assert!(KeyFields::new(repeat).repeat);

        // A release: previously down and releasing.
        let release: LPARAM = (0x1E << 16) | (1 << 30) | (1 << 31) | 1;
        assert!(!KeyFields::new(release).repeat);
    }

    #[test]
    fn surrogate_halves_and_whole_code_points_both_append_utf16() {
        let mut units = Vec::new();
        push_character(&mut units, 0xD83D);
        push_character(&mut units, 0xDE00);
        assert_eq!(utf16_text(&units).as_deref(), Some("😀"));

        let mut units = Vec::new();
        push_character(&mut units, 0x1F600);
        assert_eq!(utf16_text(&units).as_deref(), Some("😀"));
    }

    #[test]
    fn typed_text_includes_the_control_characters_of_named_keys() {
        assert_eq!(typed_text(&Key::Named(NamedKey::Enter)), Some("\r"));
        assert_eq!(typed_text(&Key::Character("a".into())), Some("a"));
        assert_eq!(typed_text(&Key::Named(NamedKey::ArrowLeft)), None);
    }

    fn press(logical: Logical, units: &str) -> PartialKey {
        PartialKey {
            vkey: 0,
            state: ElementState::Pressed,
            repeat: false,
            physical: PhysicalKey::Unidentified,
            location: KeyLocation::Standard,
            logical,
            key_without_modifiers: Key::Unidentified,
            units: units.encode_utf16().collect(),
            text: Text::Units(units.encode_utf16().collect()),
            owned_by_composition: false,
        }
    }

    #[test]
    fn a_composed_dead_key_shows_in_the_logical_key() {
        let fallback = Key::Character("e".into());
        let composed = press(Logical::TextOr(fallback.clone()), "ê").finish().event;
        assert_eq!(composed.logical_key, Key::Character("ê".into()));
        assert_eq!(composed.text.as_deref(), Some("ê"));

        // The dead key did not compose: both characters were typed.
        let separate = press(Logical::TextOr(fallback.clone()), "^e")
            .finish()
            .event;
        assert_eq!(separate.logical_key, fallback);
        assert_eq!(separate.text.as_deref(), Some("^e"));
    }

    /// Messages of a key on the keyboard's A key: scancode 0x1E, a first
    /// press (repeat count 1), and its release (previously down, releasing).
    const A_DOWN: LPARAM = (0x1E << 16) | 1;
    const A_UP: LPARAM = A_DOWN | (1 << 30) | (1 << 31);

    /// Queue the character a press of A produces on this thread, where
    /// assembly peeks for it, as Windows queues `WM_CHAR` after translating
    /// `WM_KEYDOWN`.
    #[track_caller]
    fn queue_character() {
        // SAFETY: An all-zero MSG is valid output storage. The first peek
        // creates this test thread's message queue; the posted character
        // targets this thread only, never a window or another process.
        let posted = unsafe {
            let mut message: MSG = mem::zeroed();
            PeekMessageW(&mut message, ptr::null_mut(), 0, 0, PM_NOREMOVE);
            PostThreadMessageW(GetCurrentThreadId(), WM_CHAR, WPARAM::from(b'a'), A_DOWN)
        };
        assert_ne!(posted, 0, "posting the character must succeed");
    }

    /// Remove the character `queue_character` queued, as the message loop
    /// does before dispatching it.
    #[track_caller]
    fn take_character() -> MSG {
        // SAFETY: An all-zero MSG is valid output storage; the filter only
        // removes a character from this test thread's queue.
        let (found, message) = unsafe {
            let mut message: MSG = mem::zeroed();
            let found = PeekMessageW(&mut message, ptr::null_mut(), WM_CHAR, WM_CHAR, PM_REMOVE);
            (found, message)
        };
        assert_ne!(
            found, 0,
            "peeking at the press must leave its character queued"
        );
        message
    }

    /// Release every key in this thread's keyboard state, which assembly
    /// reads for the held modifiers. A new thread's state is not guaranteed
    /// to be empty (threads sharing input state see keys held on the real
    /// keyboard), and Control and Shift held while the tests run would turn
    /// a typed "a" into another key.
    #[track_caller]
    fn release_all_keys() {
        let state = [0u8; 256];

        // SAFETY: The state has the 256 entries SetKeyboardState reads, and
        // it replaces only this thread's keyboard state.
        let set = unsafe { SetKeyboardState(state.as_ptr()) };
        assert_ne!(
            set, 0,
            "setting the test thread's keyboard state must succeed"
        );
    }

    /// Run `test` on a new thread with no key held, so peeking sees a queue
    /// of its own: empty at the start, discarded at the end even if an
    /// assertion fails. No window or desktop is needed.
    #[track_caller]
    fn on_fresh_queue(test: impl FnOnce() + Send + 'static) {
        let test = || {
            release_all_keys();
            test();
        };

        if let Err(panic) = thread::spawn(test).join() {
            panic::resume_unwind(panic);
        }
    }

    #[test]
    fn tsf_forwarded_escape_owns_only_the_composition_press_and_its_release() {
        let keys = Keyboard::default();
        let press = KeyFields {
            scancode: 1,
            extended: false,
            repeat: false,
        };
        let repeat = KeyFields {
            repeat: true,
            ..press
        };
        assert!(keys.processed_key(VK_ESCAPE, &press, ElementState::Pressed, true));
        assert!(keys.processed_key(VK_ESCAPE, &repeat, ElementState::Pressed, false));
        assert!(keys.processed_key(VK_ESCAPE, &press, ElementState::Released, false));
        assert!(!keys.processed_key(VK_ESCAPE, &press, ElementState::Pressed, false));
        // A service may consume the release. A nonrepeat press still starts
        // a new action even when Windows did not deliver the old keyup.
        assert!(keys.processed_key(VK_ESCAPE, &press, ElementState::Pressed, true));
        assert!(!keys.processed_key(VK_ESCAPE, &press, ElementState::Pressed, false));
    }

    #[test]
    fn processor_key_and_its_character_and_release_are_withheld() {
        // A service reports VK_PROCESSKEY on press. The character and the
        // physical release still belong to that press. A fresh ordinary
        // press of the same key must reach the field again.
        on_fresh_queue(|| {
            let keyboard = Keyboard::default();
            let layouts = RefCell::new(LayoutCache::default());
            let assemble = |message, wparam, lparam| {
                keyboard
                    .assemble(&layouts, ptr::null_mut(), message, wparam, lparam, false)
                    .events
            };
            let a = WPARAM::from(VK_A);

            queue_character();
            assert!(assemble(WM_KEYDOWN, WPARAM::from(VK_PROCESSKEY), A_DOWN).is_empty());

            let character = take_character();
            assert!(assemble(WM_CHAR, character.wParam, character.lParam).is_empty());
            assert!(assemble(WM_KEYUP, a, A_UP).is_empty());

            queue_character();
            assert!(assemble(WM_KEYDOWN, a, A_DOWN).is_empty());
            let character = take_character();
            let pressed = assemble(WM_CHAR, character.wParam, character.lParam);
            assert_eq!(pressed.len(), 1);
            assert_eq!(pressed[0].state, ElementState::Pressed);
            assert_eq!(pressed[0].text.as_deref(), Some("a"));

            let released = assemble(WM_KEYUP, a, A_UP);
            assert_eq!(released.len(), 1);
            assert_eq!(released[0].state, ElementState::Released);
        });
    }

    #[test]
    fn events_completed_out_of_order_keep_the_ownership_of_their_own_messages() {
        // A press peeking at the queue lets a nested message complete a
        // second event first. Each event keeps whether the composition owned
        // its own message when they are delivered in order.
        let pending = PendingEvents::default();
        let first = pending.start();
        let second = pending.start();

        let application_key = press(Logical::This(Key::Character("b".into())), "b");
        assert!(
            pending
                .complete(second, application_key.finish())
                .is_empty()
        );

        let mut composition_key = press(Logical::This(Key::Character("a".into())), "a");
        composition_key.owned_by_composition = true;
        let events = Outcome::handled(pending.complete(first, composition_key.finish())).events;

        assert_eq!(events.len(), 1);
        assert_eq!(events[0].text.as_deref(), Some("b"));
    }

    #[test]
    fn fixed_text_replaces_control_characters() {
        let mut key = press(Logical::This(Key::Character("a".into())), "\u{1}");
        key.text = Text::Fixed(Some("a".into()));
        let event = key.finish().event;
        assert_eq!(event.text.as_deref(), Some("a"));
        assert_eq!(event.text_with_all_modifiers.as_deref(), Some("\u{1}"));
    }
}
