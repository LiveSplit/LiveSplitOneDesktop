//! Native edit snapshots and delivery envelopes, without application borrows.
//!
//! The runner publishes focused content; platform responders read cached admission
//! and enqueue weak field identities. Delivery rechecks both native window and
//! current field identity. Closing the state permanently invalidates callbacks.

use crate::{
    WindowId,
    text::editor::editing::{Action, Context, Token},
};

#[cfg(any(target_os = "macos", test))]
use std::cell::RefCell;

/// The native focus source may be an owner forwarding keys into a text popup.
/// Keep its identity separate from the actual editor, so a late selection cannot
/// fall through a closed popup and operate on an owner's field instead.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Publication {
    pub source: WindowId,
    pub target: WindowId,
    pub editor: Context,
}

/// Owned native selection. It contains neither field contents nor a strong view
/// handle; native IDs and a weak focus interval must still match at delivery.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Request {
    pub source: WindowId,
    pub target: WindowId,
    pub field: Token,
    pub action: Action,
}

impl Publication {
    fn allows(&self, source: WindowId, action: Action) -> bool {
        self.source == source
            && self.editor.target.is_live()
            && self.editor.availability.allows(action)
    }

    /// Capture one allowed action with this exact window and focus interval.
    pub fn request(&self, source: WindowId, action: Action) -> Option<Request> {
        self.allows(source, action).then(|| Request {
            source,
            target: self.target,
            field: self.editor.target.clone(),
            action,
        })
    }

    /// Revalidate the complete native envelope before editing. A live field
    /// alone is insufficient after its popup or native window is replaced.
    pub fn admits(&self, request: &Request) -> bool {
        self.source == request.source
            && self.target == request.target
            && self.editor.admits(&request.field, request.action)
    }
}

/// Callback cache, shared only within one native application's UI thread.
#[cfg(any(target_os = "macos", test))]
#[derive(Default)]
pub enum State {
    #[default]
    Empty,
    Editor(Publication),
    Closed,
}

#[cfg(any(target_os = "macos", test))]
impl State {
    /// Replace scalar/weak metadata only; equal timer-frame snapshots retain the
    /// existing cache and neither rebuild native items nor touch the pasteboard.
    pub fn publish(&mut self, next: Option<Publication>) {
        if matches!(self, Self::Closed) {
            return;
        }

        match (self, next) {
            (Self::Editor(current), Some(next)) if *current == next => {}
            (state, Some(next)) => *state = Self::Editor(next),
            (state, None) => *state = Self::Empty,
        }
    }

    /// Cached admission for the native responder, without invoking UI or OS APIs.
    pub fn allows(&self, source: WindowId, action: Action) -> bool {
        matches!(self, Self::Editor(current) if current.allows(source, action))
    }

    /// Copy selection identity while borrowed, then release the cache before
    /// publishing/waking. Native APIs and callbacks may reenter the event loop.
    pub fn request(&self, source: WindowId, action: Action) -> Option<Request> {
        match self {
            Self::Editor(current) => current.request(source, action),
            _ => None,
        }
    }

    /// Shutdown cannot be undone by a late reconciliation or retained responder.
    pub fn close(&mut self) {
        *self = Self::Closed;
    }
}

/// Capture identity before a native availability check can reenter. Release the
/// cache borrow first; even if that check publishes another focused editor, the
/// selection still belongs to its original field and will be revalidated later.
#[cfg(any(target_os = "macos", test))]
pub fn select(
    state: &RefCell<State>,
    source: WindowId,
    action: Action,
    native_allows: impl FnOnce() -> bool,
) -> Option<Request> {
    let request = state.borrow().request(source, action)?;

    native_allows().then_some(request)
}

#[cfg(test)]
mod tests {
    use crate::{
        WindowId,
        platform::desktop::application::editing::{Publication, State, select},
        text::editor::editing::{Action, Availability, Context, Focus},
    };
    use std::cell::RefCell;

    #[test]
    fn native_selection_preserves_the_popup_and_cannot_retarget_another_source() {
        let owner = WindowId::from_raw(1);
        let popup = WindowId::from_raw(2);
        let mut focus = Focus::default();
        let mut state = State::default();
        state.publish(Some(Publication {
            source: owner,
            target: popup,
            editor: Context::new(
                focus.token(),
                Availability {
                    can_undo: true,
                    ..Availability::default()
                },
            ),
        }));
        let request = state.request(owner, Action::Undo).unwrap();
        assert_eq!(request.source, owner);
        assert_eq!(request.target, popup);
        assert!(!state.allows(popup, Action::Undo));
        assert!(state.request(owner, Action::Copy).is_none());
        focus.reset();
        assert!(!state.allows(owner, Action::Undo));
        assert!(!request.field.is_live());
    }

    #[test]
    fn closed_cache_cannot_be_revived_by_late_publication() {
        let focus = Focus::default();
        let source = WindowId::from_raw(1);

        let publication = Publication {
            source,
            target: source,
            editor: Context::new(
                focus.token(),
                Availability {
                    can_delete: true,
                    ..Availability::default()
                },
            ),
        };

        let mut state = State::default();
        state.publish(Some(publication.clone()));
        assert!(state.allows(source, Action::Delete));
        state.close();
        state.publish(Some(publication));
        assert!(state.request(source, Action::Delete).is_none());
    }

    #[test]
    fn revalidation_rejects_replaced_windows_and_changed_edit_availability() {
        let source = WindowId::from_raw(1);
        let focus = Focus::default();

        let mut publication = Publication {
            source,
            target: source,
            editor: Context::new(
                focus.token(),
                Availability {
                    can_undo: true,
                    ..Availability::default()
                },
            ),
        };

        let mut state = State::default();
        state.publish(Some(publication.clone()));
        let request = state.request(source, Action::Undo).unwrap();
        assert!(publication.admits(&request));
        publication.target = WindowId::from_raw(2);
        assert!(!publication.admits(&request));
        publication.target = source;
        publication.editor.availability.can_undo = false;
        assert!(!publication.admits(&request));
    }

    #[test]
    fn native_availability_reentry_cannot_retarget_the_selected_field() {
        let source = WindowId::from_raw(1);
        let first = Focus::default();
        let second = Focus::default();

        let availability = Availability {
            can_undo: true,
            ..Availability::default()
        };

        let before = Publication {
            source,
            target: source,
            editor: Context::new(first.token(), availability),
        };

        let after = Publication {
            source,
            target: source,
            editor: Context::new(second.token(), availability),
        };

        let state = RefCell::new(State::default());
        state.borrow_mut().publish(Some(before.clone()));
        let selected = select(&state, source, Action::Undo, || {
            state.borrow_mut().publish(Some(after.clone()));
            true
        })
        .unwrap();
        assert!(before.admits(&selected));
        assert!(!after.admits(&selected));
        assert!(select(&state, source, Action::Undo, || false).is_none());
    }
}
