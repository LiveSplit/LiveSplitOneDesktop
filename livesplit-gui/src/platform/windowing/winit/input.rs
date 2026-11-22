//! Conversions from winit's input events to the GUI's input types.
//!
//! Most fields translate directly. The wheel backend supplies discrete steps
//! alongside content distance for line input. Native scan codes are dropped
//! because nothing reads them. Winit
//! cannot tell a wheel from a touchpad, so every scroll is of an unknown
//! source and the wheel policy keeps judging the delta itself.

use crate::{
    interaction::{
        events::{
            ElementState, Ime, ImeHint, ImeSurrounding, Key, KeyEvent, ModifiersState, MouseButton,
            MouseScrollDelta, PhysicalKey, ScrollSource, TouchPhase,
        },
        scroll::wheel,
    },
    platform::windowing::{ImeArea, ImeRequest, ImeRequestError},
};
use dpi::{Position, Size};
use winit::{event, keyboard, window};

/// The source winit's scroll events are reported with; see the module docs.
pub(crate) const SCROLL_SOURCE: ScrollSource = ScrollSource::Unknown;

pub(crate) fn element_state(state: event::ElementState) -> ElementState {
    match state {
        event::ElementState::Pressed => ElementState::Pressed,
        event::ElementState::Released => ElementState::Released,
    }
}

pub(crate) fn mouse_button(button: event::MouseButton) -> MouseButton {
    match button {
        event::MouseButton::Left => MouseButton::Left,
        event::MouseButton::Right => MouseButton::Right,
        event::MouseButton::Middle => MouseButton::Middle,
        event::MouseButton::Back => MouseButton::Back,
        event::MouseButton::Forward => MouseButton::Forward,
        // winit numbers its extra buttons from zero for Left; keep that
        // number so distinct buttons stay distinct.
        other => MouseButton::Other(u16::from(other as u8)),
    }
}

/// None for a delta unit winit may add later: no consumer could know how far
/// it scrolls, so the event is dropped as consumers previously ignored it.
pub(crate) fn scroll_delta(delta: event::MouseScrollDelta) -> Option<MouseScrollDelta> {
    match delta {
        event::MouseScrollDelta::LineDelta(x, y) => Some(wheel::from_winit_lines(x, y)),
        event::MouseScrollDelta::PixelDelta(position) => {
            Some(MouseScrollDelta::PixelDelta(position))
        }
        _ => None,
    }
}

pub(crate) fn touch_phase(phase: event::TouchPhase) -> TouchPhase {
    match phase {
        event::TouchPhase::Started => TouchPhase::Started,
        event::TouchPhase::Moved => TouchPhase::Moved,
        event::TouchPhase::Ended => TouchPhase::Ended,
        event::TouchPhase::Cancelled => TouchPhase::Cancelled,
    }
}

pub(crate) fn modifiers(state: keyboard::ModifiersState) -> ModifiersState {
    let mut modifiers = ModifiersState::empty();
    modifiers.set(ModifiersState::SHIFT, state.shift_key());
    modifiers.set(ModifiersState::CONTROL, state.control_key());
    modifiers.set(ModifiersState::ALT, state.alt_key());
    modifiers.set(ModifiersState::META, state.meta_key());
    modifiers
}

pub(crate) fn key(key: &keyboard::Key) -> Key {
    match key {
        keyboard::Key::Named(named) => Key::Named(*named),
        keyboard::Key::Character(text) => Key::Character(text.clone()),
        keyboard::Key::Unidentified(_) => Key::Unidentified,
        keyboard::Key::Dead(character) => Key::Dead(*character),
    }
}

pub(crate) fn physical_key(key: keyboard::PhysicalKey) -> PhysicalKey {
    match key {
        keyboard::PhysicalKey::Code(code) => PhysicalKey::Code(code),
        keyboard::PhysicalKey::Unidentified(_) => PhysicalKey::Unidentified,
    }
}

pub(crate) fn key_event(event: &event::KeyEvent) -> KeyEvent {
    KeyEvent {
        physical_key: physical_key(event.physical_key),
        logical_key: key(&event.logical_key),
        text: event.text.clone(),
        location: event.location,
        state: element_state(event.state),
        repeat: event.repeat,
        text_with_all_modifiers: event.text_with_all_modifiers.clone(),
        key_without_modifiers: key(&event.key_without_modifiers),
    }
}

pub(crate) fn ime_hint(hint: ImeHint) -> window::ImeHint {
    let mut native = window::ImeHint::NONE;
    native.set(
        window::ImeHint::SENSITIVE_DATA,
        hint.contains(ImeHint::SENSITIVE_DATA),
    );
    native
}

pub(crate) fn ime(event: event::Ime) -> Ime {
    match event {
        event::Ime::Enabled => Ime::Enabled,
        event::Ime::Preedit(text, cursor) => Ime::Preedit(text, cursor),
        event::Ime::Commit(text) => Ime::Commit(text),
        event::Ime::DeleteSurrounding {
            before_bytes,
            after_bytes,
            surrounding_text,
        } => Ime::DeleteSurrounding {
            before_bytes,
            after_bytes,
            // winit validated the positions, so the conversion keeps them.
            surrounding: surrounding_text.and_then(|surrounding| {
                let (cursor, anchor, offset) = (
                    surrounding.cursor(),
                    surrounding.anchor(),
                    surrounding.offset(),
                );
                ImeSurrounding::new(surrounding.into_text(), cursor, anchor, offset)
            }),
        },
        event::Ime::Disabled => Ime::Disabled,
    }
}

/// winit's form of an input-method request. Sessions always advertise
/// surrounding text, so the capability never changes while focus moves
/// between fields; secret fields share an empty excerpt instead. Only
/// Wayland's text-input protocol reads it; the other winit backends ignore it.
pub(crate) fn ime_request(request: ImeRequest) -> window::ImeRequest {
    let data =
        |hint: Option<ImeHint>, (position, size): ImeArea, surrounding: Option<&ImeSurrounding>| {
            let mut data = window::ImeRequestData::default()
                .with_cursor_area(Position::Logical(position), Size::Logical(size));

            if let Some(hint) = hint {
                data = data.with_hint_and_purpose(ime_hint(hint), window::ImePurpose::Normal);
            }

            if let Some(surrounding) = surrounding {
                data = data.with_surrounding_text(surrounding_text(surrounding));
            }

            data
        };

    match request {
        ImeRequest::Enable {
            hint,
            area,
            surrounding,
        } => {
            let capabilities = window::ImeCapabilities::new()
                .with_hint_and_purpose()
                .with_cursor_area()
                .with_surrounding_text();

            window::ImeRequest::Enable(
                window::ImeEnableRequest::new(
                    capabilities,
                    data(Some(hint), area, Some(&surrounding)),
                )
                .expect("enabling sends every capability it advertises"),
            )
        }
        ImeRequest::Update {
            hint,
            area,
            surrounding,
        } => window::ImeRequest::Update(data(hint, area, surrounding.as_deref())),
        ImeRequest::Disable => window::ImeRequest::Disable,
    }
}

/// An excerpt is always shorter than winit's limit and ends on character
/// boundaries (`ImeSurrounding::around_selection_without`), so the conversion
/// holds.
fn surrounding_text(surrounding: &ImeSurrounding) -> window::ImeSurroundingText {
    window::ImeSurroundingText::new(
        surrounding.text().to_owned(),
        surrounding.cursor(),
        surrounding.anchor(),
    )
    .expect("excerpts fit winit's surrounding-text limits")
    // winit passes the offset back with deletions computed against the
    // excerpt (see `ImeSurrounding`).
    .with_offset(surrounding.offset())
}

pub(crate) fn ime_request_error(error: window::ImeRequestError) -> ImeRequestError {
    match error {
        window::ImeRequestError::NotEnabled => ImeRequestError::NotEnabled,
        window::ImeRequestError::AlreadyEnabled => ImeRequestError::AlreadyEnabled,
        window::ImeRequestError::NotSupported => ImeRequestError::NotSupported,
        other => ImeRequestError::Other(other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        interaction::events::{KeyCode, KeyLocation, NamedKey},
        platform::windowing::winit::input::*,
    };
    use winit::keyboard::{NativeKey, NativeKeyCode};

    #[test]
    fn key_events_keep_their_meaning_and_text_but_not_native_codes() {
        let native = event::KeyEvent {
            physical_key: keyboard::PhysicalKey::Unidentified(NativeKeyCode::Windows(0x1c)),
            logical_key: keyboard::Key::Character("é".into()),
            text: Some("é".into()),
            location: KeyLocation::Standard,
            state: event::ElementState::Pressed,
            repeat: true,
            text_with_all_modifiers: Some("É".into()),
            key_without_modifiers: keyboard::Key::Unidentified(NativeKey::Windows(0x1c)),
        };

        assert_eq!(
            key_event(&native),
            KeyEvent {
                physical_key: PhysicalKey::Unidentified,
                logical_key: Key::Character("é".into()),
                text: Some("é".into()),
                location: KeyLocation::Standard,
                state: ElementState::Pressed,
                repeat: true,
                text_with_all_modifiers: Some("É".into()),
                key_without_modifiers: Key::Unidentified,
            },
        );
        assert_eq!(
            physical_key(keyboard::PhysicalKey::Code(KeyCode::KeyA)),
            PhysicalKey::Code(KeyCode::KeyA),
        );
        assert_eq!(
            key(&keyboard::Key::Named(NamedKey::Enter)),
            Key::Named(NamedKey::Enter),
        );
    }

    #[test]
    fn modifiers_translate_flag_by_flag() {
        let native = keyboard::ModifiersState::SHIFT | keyboard::ModifiersState::META;

        assert_eq!(
            modifiers(native),
            ModifiersState::SHIFT | ModifiersState::META,
        );
        assert_eq!(
            modifiers(keyboard::ModifiersState::empty()),
            ModifiersState::empty(),
        );
    }

    #[test]
    fn extra_mouse_buttons_stay_distinct() {
        assert_eq!(mouse_button(event::MouseButton::Left), MouseButton::Left);
        assert_ne!(
            mouse_button(event::MouseButton::Button6),
            mouse_button(event::MouseButton::Button7),
        );
    }

    #[test]
    fn ime_requests_always_advertise_surrounding_text_and_send_excerpts() {
        let area = (
            dpi::LogicalPosition::new(10.0, 20.0),
            dpi::LogicalSize::new(2.0, 18.0),
        );

        // A secret field shares an empty excerpt, never its text.
        let window::ImeRequest::Enable(enable) = ime_request(ImeRequest::Enable {
            hint: ImeHint::SENSITIVE_DATA,
            area,
            surrounding: Default::default(),
        }) else {
            panic!("an enable request stays an enable request");
        };
        assert!(enable.capabilities().surrounding_text());
        let shared = enable.request_data().surrounding_text.as_ref().unwrap();
        assert_eq!(
            (shared.text(), shared.cursor(), shared.anchor()),
            ("", 0, 0)
        );
        assert_eq!(
            enable.request_data().hint_and_purpose,
            Some((window::ImeHint::SENSITIVE_DATA, window::ImePurpose::Normal))
        );

        let excerpt = ImeSurrounding::around_selection("foobar", 3, 6);
        for (hint, surrounding) in [
            (Some(ImeHint::NONE), None),
            (None, Some(std::rc::Rc::new(excerpt))),
        ] {
            let window::ImeRequest::Update(data) = ime_request(ImeRequest::Update {
                hint,
                area,
                surrounding: surrounding.clone(),
            }) else {
                panic!("an update request stays an update request");
            };
            assert_eq!(
                data.surrounding_text.map(|shared| (
                    shared.text().to_owned(),
                    shared.cursor(),
                    shared.anchor()
                )),
                surrounding.map(|_| ("foobar".to_owned(), 6, 3))
            );
            assert!(data.cursor_area.is_some());
            assert_eq!(data.hint_and_purpose.is_some(), hint.is_some());
        }
    }

    #[test]
    fn an_excerpts_offset_goes_to_winit_and_comes_back_with_a_deletion() {
        // An excerpt of a long value starts past its beginning.
        let value = "a".repeat(5000);
        let excerpt = ImeSurrounding::around_selection(&value, 5000, 5000);
        assert_ne!(excerpt.offset(), 0);
        let shared = surrounding_text(&excerpt);
        assert_eq!(shared.offset(), excerpt.offset());

        let Ime::DeleteSurrounding { surrounding, .. } = ime(event::Ime::DeleteSurrounding {
            before_bytes: 1,
            after_bytes: 0,
            surrounding_text: Some(shared),
        }) else {
            panic!("a deletion stays a deletion");
        };
        assert_eq!(surrounding, Some(excerpt));
    }
}
