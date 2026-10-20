//! UI-thread application fixture and observable owner callbacks for popup flow.
//!
//! This owns one ordinary software-rendered owner and its callback log; popup
//! content and all native operations stay in the real runner. Closing the desired
//! owner lets failure/success cleanup use normal descendant-first removal.

use crate::FontContext;
use crate::GuiResult;
use crate::application::{Application, WindowKey};
use crate::widgets::{Row, Widget, WidgetEvent};
use crate::{FrameRequest, WindowDefinition};
use winit::{
    dpi::PhysicalSize,
    event::Ime,
    keyboard::{Key, ModifiersState},
    window::{Theme, Window, WindowAttributes},
};

// One stable logical owner key; physical native IDs are always obtained from
// actual windows. Its dimensions leave room for both scripted menu entries.
pub(in crate::application) const OWNER_KEY: WindowKey = WindowKey::new(1);
// A distinct logical window keeps the loop alive after accepting OWNER_KEY's close.
const KEEPALIVE_KEY: WindowKey = WindowKey::new(2);
const OWNER_SIZE: PhysicalSize<u32> = PhysicalSize::new(240, 200);
// A visible fixture title lets desktop tooling identify the real owner when a
// native focus timeout needs investigation; production window titles are unused.
const OWNER_TITLE: &str = "Popup input fixture";

#[derive(Debug, PartialEq)]
pub(super) enum Effect {
    ContextMenu,
    Focus(bool),
    Keyboard(Key),
    Modifiers(ModifiersState),
    Ime(Ime),
}

enum Owner {
    Open,
    Closed,
}

pub(in crate::application) struct TraceApp {
    owner: Owner,
    // The lifetime harness keeps an independent ordinary window so accepting the
    // tested owner's close does not exit before native Destroyed observations.
    lifetime_test: bool,
    pub(super) effects: Vec<Effect>,
    pub(super) results: Vec<crate::PopupResult>,
    pub(super) color_target: Option<(crate::PopupSourceId, crate::widgets::ColorPickerHandle)>,
    pub(super) text_fields: Option<Row<()>>,
}

impl TraceApp {
    pub(in crate::application) fn new(lifetime_test: bool) -> Self {
        Self {
            owner: Owner::Open,
            lifetime_test,
            effects: Vec::new(),
            results: Vec::new(),
            color_target: None,
            text_fields: None,
        }
    }

    pub(in crate::application) fn close_owner(&mut self) {
        self.owner = Owner::Closed;
    }
}

impl Application for TraceApp {
    type Command = ();
    type Content<'a> = &'a mut Self;
    fn content(&self, _key: WindowKey) -> Option<&dyn crate::WindowPresentation> {
        Some(self)
    }
    fn content_mut(&mut self, _key: WindowKey) -> Option<Self::Content<'_>> {
        Some(self)
    }
    fn apply_window_update(&mut self, update: crate::widgets::WidgetUpdate<()>) -> bool {
        update.needs_redraw
    }
    fn hardware_acceleration(&self) -> bool {
        false
    }
    fn windows(&self) -> Vec<WindowDefinition> {
        let mut windows = match self.owner {
            Owner::Open => vec![WindowDefinition::new(
                OWNER_KEY,
                WindowAttributes::default()
                    .with_title(OWNER_TITLE)
                    .with_surface_size(OWNER_SIZE),
            )],
            Owner::Closed => Vec::new(),
        };
        if self.lifetime_test {
            windows.push(WindowDefinition::new(
                KEEPALIVE_KEY,
                WindowAttributes::default()
                    .with_title("")
                    .with_surface_size(OWNER_SIZE),
            ));
        }
        windows
    }

    fn take_global_redraw_request(&mut self) -> bool {
        false
    }
    fn on_window_opened(&mut self, _key: WindowKey, _window: &dyn Window) -> GuiResult<()> {
        Ok(())
    }
    fn on_window_close_requested(&mut self, _key: WindowKey) -> bool {
        self.lifetime_test
    }
    fn on_window_closed(&mut self, key: WindowKey) {
        if self.lifetime_test && key == OWNER_KEY {
            self.owner = Owner::Closed;
        }
    }
    fn on_system_theme_changed(&mut self, _theme: Option<Theme>) {}
}

impl crate::WindowPresentation for TraceApp {
    fn frame_request(&self) -> FrameRequest {
        FrameRequest {
            animation: false,
            deadline: None,
        }
    }
    fn render(
        &mut self,
        canvas: &skia_safe::Canvas,
        _fonts: &FontContext,
        _width: f32,
        _height: f32,
        _state: crate::widgets::RenderState,
    ) -> GuiResult<Option<winit::dpi::LogicalSize<f64>>> {
        canvas.clear(skia_safe::Color::WHITE);
        Ok(None)
    }
    fn ime_allowed(&self) -> bool {
        false
    }
    fn ime_cursor_area(&self) -> Option<crate::ImeCursorArea> {
        None
    }
}

impl crate::WindowContent for TraceApp {
    type Command = ();
    fn handle_event(
        &mut self,
        event: crate::widgets::WidgetEvent<'_>,
    ) -> crate::widgets::WidgetUpdate<()> {
        match event {
            crate::widgets::WidgetEvent::ContextMenu { .. } => {
                self.effects.push(Effect::ContextMenu);
            }
            crate::widgets::WidgetEvent::Focused(focused) => {
                self.effects.push(Effect::Focus(focused))
            }
            crate::widgets::WidgetEvent::ModifiersChanged(modifiers) => {
                self.effects.push(Effect::Modifiers(modifiers))
            }
            crate::widgets::WidgetEvent::KeyboardInput(event) => self
                .effects
                .push(Effect::Keyboard(event.logical_key.clone())),
            crate::widgets::WidgetEvent::Ime(event) => self.effects.push(Effect::Ime(event)),
            _ => {}
        }
        crate::widgets::WidgetUpdate::none()
    }
    fn popup_result(&mut self, result: &crate::PopupResult) -> crate::widgets::WidgetUpdate<()> {
        // Native text-menu checks install their widget tree on the opener. Route
        // the real callback into it, so no later input/frame has to apply edits.
        let update = self
            .text_fields
            .as_mut()
            .map_or_else(crate::widgets::WidgetUpdate::none, |fields| {
                fields.handle_event(WidgetEvent::PopupResult(result))
            });
        if let Some((source, handle)) = &self.color_target
            && let Some(crate::PopupValue::Color(color)) = result.for_source(source)
        {
            handle.set(color);
        }
        self.results.push(result.clone());
        update
    }
    fn handle_accessibility_action(
        &mut self,
        _path: &[usize],
        _request: &accesskit::ActionRequest,
    ) -> crate::widgets::WidgetUpdate<()> {
        crate::widgets::WidgetUpdate::none()
    }
}
