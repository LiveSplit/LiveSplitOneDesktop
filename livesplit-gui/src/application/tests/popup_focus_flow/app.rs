//! UI-thread application fixture and observable owner callbacks for popup flow.
//!
//! This owns one ordinary software-rendered owner and its callback log; popup
//! content and all native operations stay in the real runner. Closing the desired
//! owner lets failure/success cleanup use normal descendant-first removal.

use super::*;
use crate::FontContext;
use crate::{AccessibilityTreeState, FrameRequest, ImeCursorArea, WindowDefinition};
use skia_safe::{Canvas, Color, Point};
use winit::{
    cursor::CursorIcon,
    dpi::LogicalSize,
    event::{ElementState, Ime, KeyEvent, MouseButton, MouseScrollDelta},
    keyboard::{Key, ModifiersState},
    window::{Theme, WindowAttributes},
};

// One stable logical owner key; physical native IDs are always obtained from
// actual windows. Its dimensions leave room for both scripted menu entries.
pub(super) const OWNER_KEY: WindowKey = WindowKey::new(1);
const OWNER_SIZE: PhysicalSize<u32> = PhysicalSize::new(240, 200);

#[derive(Debug, PartialEq)]
pub(super) enum Effect {
    Popup,
    Focus(bool),
    Keyboard(Key),
    Modifiers(ModifiersState),
    Ime(Ime),
}

enum Owner {
    Open,
    Closed,
}

pub(super) struct TraceApp {
    owner: Owner,
    pub(super) effects: Vec<Effect>,
}

impl TraceApp {
    pub(super) fn new() -> Self {
        Self {
            owner: Owner::Open,
            effects: Vec::new(),
        }
    }

    pub(super) fn close_owner(&mut self) {
        self.owner = Owner::Closed;
    }
}

impl Application for TraceApp {
    fn hardware_acceleration(&self) -> bool {
        false
    }
    fn windows(&self) -> Vec<WindowDefinition> {
        match self.owner {
            Owner::Open => vec![WindowDefinition::new(
                OWNER_KEY,
                WindowAttributes::default()
                    .with_title("")
                    .with_surface_size(OWNER_SIZE),
            )],
            Owner::Closed => Vec::new(),
        }
    }
    fn take_global_redraw_request(&mut self) -> bool {
        false
    }
    fn on_window_popup_state_changed(&mut self, _: WindowKey) -> bool {
        self.effects.push(Effect::Popup);
        false
    }
    fn on_window_opened(&mut self, _: WindowKey, _: &dyn Window) -> GuiResult<()> {
        Ok(())
    }
    fn on_window_close_requested(&mut self, _: WindowKey) -> bool {
        false
    }
    fn on_window_closed(&mut self, _: WindowKey) {}
    fn on_window_focused(&mut self, _: WindowKey, focused: bool) -> bool {
        self.effects.push(Effect::Focus(focused));
        false
    }
    fn on_system_theme_changed(&mut self, _: Option<Theme>) {}
    fn on_window_modifiers_changed(&mut self, _: WindowKey, modifiers: ModifiersState) {
        self.effects.push(Effect::Modifiers(modifiers));
    }
    fn on_window_cursor_moved(&mut self, _: WindowKey, _: &dyn Window, _: Point) -> bool {
        false
    }
    fn on_window_cursor_left(&mut self, _: WindowKey) -> bool {
        false
    }
    fn on_window_frame(&mut self, _: WindowKey, _: &dyn Window, _: Instant) -> bool {
        false
    }
    fn window_frame_request(&self, _: WindowKey) -> FrameRequest {
        FrameRequest {
            animation: false,
            deadline: None,
        }
    }
    fn on_window_mouse_input(
        &mut self,
        _: WindowKey,
        _: &dyn Window,
        _: Option<Point>,
        _: ElementState,
        _: MouseButton,
    ) -> bool {
        false
    }
    fn on_window_mouse_wheel(&mut self, _: WindowKey, _: &MouseScrollDelta) -> bool {
        false
    }
    fn on_window_keyboard_input(&mut self, _: WindowKey, event: &KeyEvent) -> bool {
        self.effects
            .push(Effect::Keyboard(event.logical_key.clone()));
        false
    }
    fn on_window_ime(&mut self, _: WindowKey, event: Ime) -> bool {
        self.effects.push(Effect::Ime(event));
        false
    }
    fn on_window_resized(&mut self, _: WindowKey, _: LogicalSize<f64>, _: f64) -> GuiResult<()> {
        Ok(())
    }
    fn on_window_scale_factor_changed(
        &mut self,
        _: WindowKey,
        _: LogicalSize<f64>,
        _: f64,
    ) -> GuiResult<()> {
        Ok(())
    }
    fn render_window(
        &mut self,
        _: WindowKey,
        canvas: &Canvas,
        _: &FontContext,
        _: f32,
        _: f32,
        _: crate::widgets::RenderState,
    ) -> GuiResult<Option<LogicalSize<f64>>> {
        canvas.clear(Color::WHITE);
        Ok(None)
    }
    fn ime_allowed(&self, _: WindowKey) -> bool {
        false
    }
    fn ime_cursor_area(&self, _: WindowKey) -> Option<ImeCursorArea> {
        None
    }
    fn cursor_icon(&self, _: WindowKey) -> CursorIcon {
        CursorIcon::Default
    }
    fn accessibility_tree(
        &mut self,
        _: WindowKey,
        _: &dyn Window,
        _: &FontContext,
        _: f32,
        _: f32,
    ) -> Option<AccessibilityTreeState> {
        None
    }
    fn on_accessibility_action(
        &mut self,
        _: WindowKey,
        _: &[usize],
        _: accesskit::ActionRequest,
    ) -> bool {
        false
    }
}
