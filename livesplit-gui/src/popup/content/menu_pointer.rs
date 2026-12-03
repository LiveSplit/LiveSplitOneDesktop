//! Pointer hit results for application-drawn command menus. The menu supplies
//! the enabled command at the actual pointer position and owns its delivery.
//! Keyboard and accessibility focus can move independently of this target.

use crate::{
    graphics::Point,
    interaction::{
        bindings::popup,
        events::{CursorIcon, ElementState, MouseButton},
    },
    popup::PopupUpdate,
};

/// The physical pointer and its hit are independent of keyboard selection.
pub(crate) struct MenuPointer<C> {
    gesture: popup::Pointer,
    // A hit belongs to one physical position. Leaving the surface discards
    // both, even if a keyboard selection or submenu remains highlighted.
    hit: Option<(Point, MenuTarget<C>)>,
}

impl<C> Default for MenuPointer<C> {
    fn default() -> Self {
        Self {
            gesture: popup::Pointer::default(),
            hit: None,
        }
    }
}

impl<C: Copy> MenuPointer<C> {
    pub(crate) fn update(&mut self, position: Point, target: MenuTarget<C>) {
        self.hit = Some((position, target));
    }

    pub(crate) fn position(&self) -> Option<Point> {
        self.hit.map(|(position, _)| position)
    }

    fn target(&self) -> MenuTarget<C> {
        self.hit
            .map_or(MenuTarget::Background, |(_, target)| target)
    }

    pub(crate) fn cursor_icon(&self) -> CursorIcon {
        match self.target() {
            MenuTarget::Command(_) => CursorIcon::Pointer,
            MenuTarget::Row(_) | MenuTarget::Background => CursorIcon::Default,
        }
    }

    pub(crate) fn leave(&mut self) {
        self.hit = None;
    }
}

/// Shared button dispatch for command menus. Each menu resolves its own
/// geometry on motion and delivers the result to the appropriate owner.
pub(crate) trait PointerMenu {
    type Command: Copy;

    fn menu_pointer(&mut self) -> &mut MenuPointer<Self::Command>;

    fn track_menu_pointer(&mut self, position: Point) -> PopupUpdate;

    fn activate_menu_target(&mut self, target: MenuTarget<Self::Command>) -> PopupUpdate;

    fn dismiss_pointer_help(&mut self) {}

    fn menu_mouse_input(
        &mut self,
        state: ElementState,
        button: MouseButton,
        position: Option<Point>,
    ) -> PopupUpdate {
        let pointer = self.menu_pointer();
        let previous = pointer.position();
        match pointer.gesture.action(popup::Kind::Menu, state, button) {
            // The release that opened a menu must not hover a newly exposed
            // submenu or disturb the initial keyboard selection.
            popup::PointerAction::None => PopupUpdate::none(),
            popup::PointerAction::Cancel => PopupUpdate::close(),
            popup::PointerAction::Track => {
                self.dismiss_pointer_help();
                position
                    .or(previous)
                    .map_or_else(PopupUpdate::none, |point| self.track_menu_pointer(point))
            }
            popup::PointerAction::Accept => {
                // A release can land on another row without a motion event.
                let moved = position.filter(|&point| Some(point) != previous);
                let redraw = moved.is_some_and(|point| self.track_menu_pointer(point).redraw_popup);
                self.dismiss_pointer_help();
                let target = self.menu_pointer().target();
                let mut update = self.activate_menu_target(target);
                update.redraw_popup |= redraw;
                update
            }
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) enum MenuTarget<C> {
    Background,
    Row(usize),
    Command(C),
}

impl<C> MenuTarget<C> {
    /// Retain the row for menu-specific interactions such as opening a
    /// submenu on hover. Only a direct command gets the hand cursor.
    pub(crate) fn at(row: Option<usize>, command: impl FnOnce(usize) -> Option<C>) -> Self {
        match row {
            Some(index) => command(index).map_or(Self::Row(index), Self::Command),
            None => Self::Background,
        }
    }

    /// Use the same hit that supplied the cursor. The opener decides how far
    /// a command closes the hierarchy; a click on the background dismisses it.
    pub(crate) fn activate(
        self,
        command: impl FnOnce(C) -> PopupUpdate,
        row: impl FnOnce(usize) -> PopupUpdate,
    ) -> PopupUpdate {
        match self {
            Self::Command(value) => command(value),
            Self::Row(index) => row(index),
            Self::Background => PopupUpdate::close(),
        }
    }
}
