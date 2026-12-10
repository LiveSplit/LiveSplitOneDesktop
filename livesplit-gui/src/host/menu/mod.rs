//! Caller-owned native menu descriptions and opaque command delivery.
//!
//! Applications supply localized text, availability and command identities. The
//! platform owns native shortcuts, responder-chain actions and tracking lifetime.
//! A publication revision changes whenever presentation changes; command tokens
//! have a separate caller-owned generation so presentation refreshes need not
//! invalidate an otherwise valid action. Revalidate tokens before dispatch.

use crate::{input::Navigation, text::editor::editing};

/// Opaque application selection, copied by a native callback without app access.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Command {
    pub generation: u64,
    pub index: usize,
}

/// A publication retained by its application until replaced. Reuse the revision
/// while unchanged; do not reuse one revision for different menu contents.
pub struct Definition {
    pub revision: u64,
    pub menus: Vec<Group>,
}

/// One titled group. The first top-level group is the application menu.
pub struct Group {
    pub title: String,
    pub role: Role,
    pub items: Vec<Item>,
}

/// Register the window menu with the platform so its native window list works.
#[derive(Clone, Copy)]
pub enum Role {
    Commands,
    Window,
}

/// Primary-modifier key equivalent. The backend chooses the native primary
/// modifier; callers specify the semantic key and optional Shift addition.
#[derive(Clone, Copy)]
pub struct Shortcut {
    pub key: char,
    pub shifted: bool,
}

/// Native responder-chain operations, separate from application command IDs.
#[derive(Clone, Copy)]
pub enum SystemAction {
    Quit,
    /// Close the focused window through its ordinary close-request policy.
    Close,
    /// Revisit the focused window's previous or next destination.
    Navigate(Navigation),
    Hide,
    HideOthers,
    ShowAll,
    Minimize,
    Zoom,
    BringAllToFront,
}

/// Native menu content; system text is localized by the caller too. Command
/// enabled/selected values are cached presentation, not permission to skip
/// application-side validation after asynchronous delivery.
pub enum Item {
    Command {
        title: String,
        command: Command,
        enabled: bool,
        selected: bool,
        shortcut: Option<Shortcut>,
    },
    System {
        title: String,
        action: SystemAction,
    },
    /// Standard focused editing, with backend-owned shortcuts and validation.
    /// These actions never share opaque timer/application command identities.
    Edit {
        title: String,
        action: editing::Action,
    },
    Services(String),
    Submenu(Group),
    Separator,
}
