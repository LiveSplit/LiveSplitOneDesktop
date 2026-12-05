//! The actions of an icon's menu, shared by the game icon and the segment
//! icons.
//!
//! Each menu builds its own entries and decides which actions it offers;
//! this module only names the actions and the popup ids that carry them.

/// What the user chose from an icon's menu.
#[derive(Clone, Copy)]
pub enum IconMenuAction {
    SetIcon,
    RemoveIcon,
}

impl IconMenuAction {
    pub const fn id(self) -> usize {
        match self {
            Self::SetIcon => 0,
            Self::RemoveIcon => 1,
        }
    }

    pub const fn from_id(id: usize) -> Option<Self> {
        match id {
            0 => Some(Self::SetIcon),
            1 => Some(Self::RemoveIcon),
            _ => None,
        }
    }
}
