//! Focus-scoped editing capabilities without field text or native resources.
//!
//! Controllers own focus leases; widgets lend snapshots to the window boundary.
//! A native menu may retain the weak token, never the controller or its text.
//! Losing focus invalidates queued work even if the same field regains focus.

use crate::text::editor::EditCommand;
use std::{
    cell::OnceCell,
    rc::{Rc, Weak},
};

/// Standard Edit-menu actions. Keyboard navigation uses the wider EditCommand
/// vocabulary; menu descriptions never need to expose caret/layout operations.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    Delete,
    SelectAll,
}

impl Action {
    /// Complete supported vocabulary; menu grouping/order remains caller-owned.
    pub const ALL: [Self; 7] = [
        Self::Undo,
        Self::Redo,
        Self::Cut,
        Self::Copy,
        Self::Paste,
        Self::Delete,
        Self::SelectAll,
    ];

    /// Translate once at the editing boundary, sharing keyboard execution.
    pub fn command(self) -> EditCommand {
        match self {
            Self::Undo => EditCommand::Undo,
            Self::Redo => EditCommand::Redo,
            Self::Cut => EditCommand::Cut,
            Self::Copy => EditCommand::Copy,
            Self::Paste => EditCommand::Paste,
            Self::Delete => EditCommand::DeleteSelection,
            Self::SelectAll => EditCommand::SelectAll,
        }
    }
}

/// Pure field/controller admission. Paste additionally requires a supported
/// native pasteboard format; the backend checks that when validating the menu,
/// rather than reading clipboard contents on frames or exporting any field text.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Availability {
    pub can_undo: bool,
    pub can_redo: bool,
    pub can_cut: bool,
    pub can_copy: bool,
    pub can_paste: bool,
    pub can_delete: bool,
    pub can_select_all: bool,
}

impl Availability {
    /// Recheck before execution: native validation is only cached presentation.
    pub fn allows(self, action: Action) -> bool {
        match action {
            Action::Undo => self.can_undo,
            Action::Redo => self.can_redo,
            Action::Cut => self.can_cut,
            Action::Copy => self.can_copy,
            Action::Paste => self.can_paste,
            Action::Delete => self.can_delete,
            Action::SelectAll => self.can_select_all,
        }
    }
}

/// One continuous focus interval. Allocate only when somebody requests an edit
/// snapshot; ordinary Windows/Linux input creates no lease allocation. Callers
/// must reset before replacing the focused field or moving/clearing focus.
#[derive(Default)]
pub(crate) struct Focus(OnceCell<Rc<()>>);

impl Focus {
    pub(crate) fn token(&self) -> Token {
        Token(Rc::downgrade(self.0.get_or_init(|| Rc::new(()))))
    }

    pub(crate) fn reset(&mut self) {
        self.0.take();
    }
}

/// A non-owning focus identity. Keeping it cannot retain a view, clipboard or
/// credential, and its weak allocation prevents address reuse while queued.
#[derive(Clone, Debug)]
pub struct Token(Weak<()>);

impl Token {
    /// False as soon as the controller loses that focus interval or is dropped.
    pub fn is_live(&self) -> bool {
        self.0.strong_count() != 0
    }

    /// Both identity and liveness matter; expired snapshots never authorize work.
    pub fn matches(&self, other: &Self) -> bool {
        self == other && self.is_live()
    }
}

impl PartialEq for Token {
    fn eq(&self, other: &Self) -> bool {
        Weak::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for Token {}

/// Borrow-free publication for one focused editor. No value, selection offsets,
/// preedit contents or undo snapshots cross the menu boundary.
#[derive(Clone)]
pub struct Context {
    pub target: Token,
    pub availability: Availability,
    pub(crate) native: Option<crate::text::editor::native::Candidate>,
}

impl Context {
    /// The publication for a focused editor of `target` that offers the
    /// actions in `availability`. Widgets outside this crate construct their
    /// editing context with this; the native editor attachment it leaves
    /// empty belongs to this crate's text fields.
    pub fn new(target: Token, availability: Availability) -> Self {
        Self {
            target,
            availability,
            native: None,
        }
    }

    /// A stale menu must not operate on a different/newly refocused field.
    pub fn admits(&self, target: &Token, action: Action) -> bool {
        self.target.matches(target) && self.availability.allows(action)
    }
}

// Menu publication compares only focus and capabilities. Native geometry and
// the seed are private to the runner and never participate in debug output.
impl std::fmt::Debug for Context {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Context")
            .field("target", &self.target)
            .field("availability", &self.availability)
            .finish()
    }
}

impl PartialEq for Context {
    fn eq(&self, other: &Self) -> bool {
        self.target == other.target && self.availability == other.availability
    }
}

impl Eq for Context {}

#[cfg(test)]
mod tests {
    use crate::text::editor::editing::{Action, Availability, Context, Focus};

    #[test]
    fn focus_loss_and_controller_drop_expire_retained_menu_tokens() {
        let mut focus = Focus::default();
        let first = focus.token();
        assert!(first.matches(&focus.token()));
        focus.reset();
        assert!(!first.is_live());
        let second = focus.token();
        assert!(!first.matches(&second));
        assert!(!second.matches(&first));
        drop(focus);
        assert!(!second.is_live());
    }

    #[test]
    fn changed_capabilities_reject_a_previously_enabled_selection() {
        let focus = Focus::default();
        let target = focus.token();

        let mut context = Context::new(
            target.clone(),
            Availability {
                can_copy: true,
                ..Availability::default()
            },
        );

        assert!(context.admits(&target, Action::Copy));
        assert!(!context.admits(&target, Action::Cut));
        context.availability.can_copy = false;
        assert!(!context.admits(&target, Action::Copy));
    }
}
