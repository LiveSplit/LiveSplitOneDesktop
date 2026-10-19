//! Borrowed popup content: local input, sizing and paint contracts.
//!
//! The window layer owns native placement, focus handoff, owner-event dismissal
//! and child identity. Implementations receive popup-local logical coordinates and
//! report effects without creating native windows. Borrowing this interface keeps
//! concrete storage and teardown with the owner; it requires no additional box.

use skia_safe::{Canvas, Point};
use winit::{
    cursor::CursorIcon,
    dpi::LogicalSize,
    event::{ElementState, Ime, KeyEvent, MouseButton, MouseScrollDelta},
    keyboard::ModifiersState,
};

use super::PopupUpdate;
use crate::{
    FontContext, GuiResult, ImeCursorArea, text_input::TextInputContextMenuLabelsHandle,
    theme::Appearance,
};

/// Read-only data for one popup paint. Fonts remain a separately borrowed service;
/// these inputs cannot create windows, publish effects or schedule frames.
pub(crate) struct PopupPaintInputs<'a> {
    pub(crate) appearance: Appearance,
    pub(crate) text_input_menu_labels: &'a TextInputContextMenuLabelsHandle,
}

/// Local content behavior, independent of native window and hierarchy policy.
///
/// Unhandled optional input has no effect. In particular, the default focus
/// callback does not dismiss anything: the owner retains its explicit policy for
/// simple popups, while menus report their own local hierarchy intent. IME is
/// disabled unless the content exposes an editor and its cursor geometry.
pub(super) trait PopupContent {
    /// Requested logical extent, preserving each content's minimum-size rules.
    fn logical_size(&self) -> LogicalSize<f64>;

    fn handle_focused(&mut self, _focused: bool) -> PopupUpdate {
        PopupUpdate::none()
    }

    fn handle_cursor_moved(&mut self, position: Point) -> PopupUpdate;

    fn handle_mouse_input(&mut self, state: ElementState, button: MouseButton) -> PopupUpdate;

    fn handle_mouse_wheel(&mut self, _delta: &MouseScrollDelta) -> PopupUpdate {
        PopupUpdate::none()
    }

    fn handle_modifiers_changed(&mut self, _modifiers: ModifiersState) -> PopupUpdate {
        PopupUpdate::none()
    }

    fn handle_keyboard_input(&mut self, _event: &KeyEvent) -> PopupUpdate {
        PopupUpdate::none()
    }

    fn handle_ime(&mut self, _event: Ime) -> PopupUpdate {
        PopupUpdate::none()
    }

    /// Apply pending content work at the existing pre-paint boundary. Returning
    /// no effect must not turn an idle popup into a continuous redraw source.
    fn before_render(&mut self) -> PopupUpdate {
        PopupUpdate::none()
    }

    fn render(
        &mut self,
        canvas: &Canvas,
        fonts: &FontContext,
        width: f32,
        height: f32,
        caret_visible: bool,
        paint: PopupPaintInputs<'_>,
    ) -> GuiResult<()>;

    fn cursor_icon(&self) -> CursorIcon;

    fn ime_allowed(&self) -> bool {
        false
    }

    fn ime_cursor_area(&self) -> Option<ImeCursorArea> {
        None
    }
}
