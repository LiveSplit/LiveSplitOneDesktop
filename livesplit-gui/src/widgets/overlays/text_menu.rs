//! Captured selection state and placement for a portable text editing menu.
//! Native text views provide their own menus. The active field owns command execution.

use crate::{
    graphics::Point,
    host::window::anchor::PopupAnchor,
    text::editor::TextInputContextMenuState,
    widgets::{
        ContextMenuTrigger, PopupMenuInitialSelection,
        overlays::popup_menu::geometry::compact_menu_width,
    },
};
use dpi::PhysicalPosition;

/// Where and with which actions a field's context menu opens.
#[derive(Clone)]
pub(crate) struct TextInputContextMenuPopupRequest {
    pub state: TextInputContextMenuState,
    pub initial_selection: PopupMenuInitialSelection,
    pub position: Point,
    pub screen_position: PhysicalPosition<i32>,
    pub logical_width: f64,
}

impl TextInputContextMenuPopupRequest {
    /// Standard editing-menu width in logical pixels, shared by standalone
    /// text fields and the color editor's channel fields.
    pub(crate) const WIDTH: f64 = compact_menu_width(true);

    pub(crate) fn new(
        state: TextInputContextMenuState,
        trigger: ContextMenuTrigger,
        owner_origin: PhysicalPosition<i32>,
        scale: f64,
    ) -> Self {
        let (position, initial_selection) = trigger.placement();
        Self {
            state,
            initial_selection,
            position,
            screen_position: PopupAnchor::Point(position).screen_position(owner_origin, scale),
            logical_width: Self::WIDTH,
        }
    }
}
