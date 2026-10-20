//! Windowless content/effect lifetime and geometry publication regressions.
//!
//! A borrowed adapter records its actual release; application commands can then
//! remove that content. No native window, global state, surface or GPU is used.

use crate::{
    FontContext, FrameRequest, GuiResult, ImeCursorArea, PopupResult, PopupSourceId, PopupValue,
    application::{WindowDefinition, content_dispatch::*},
    widgets::RenderState,
};
use accesskit::{Action, NodeId, TreeId};
use skia_safe::Canvas;
use std::cell::Cell;
use winit::{
    cursor::CursorIcon,
    dpi::LogicalSize,
    window::{Theme, Window},
};

const OWNER: WindowKey = WindowKey::new(1);
const MISSING: WindowKey = WindowKey::new(2);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Command {
    Close,
}

struct Content {
    command: Option<Command>,
    geometry: Option<(LogicalSize<f64>, f64)>,
}

impl WindowPresentation for Content {
    fn render(
        &mut self,
        _: &Canvas,
        _: &FontContext,
        _: f32,
        _: f32,
        _: RenderState,
    ) -> GuiResult<Option<LogicalSize<f64>>> {
        Ok(None)
    }

    fn ime_allowed(&self) -> bool {
        true
    }

    fn ime_cursor_area(&self) -> Option<ImeCursorArea> {
        None
    }

    fn resized(&mut self, size: LogicalSize<f64>, scale: f64) -> bool {
        self.geometry = Some((size, scale));
        true
    }

    fn scale_factor_changed(&mut self, size: LogicalSize<f64>, scale: f64) -> bool {
        self.resized(size, scale)
    }
}

struct Borrowed<'a> {
    content: &'a mut Content,
    active: &'a Cell<bool>,
}
impl Drop for Borrowed<'_> {
    fn drop(&mut self) {
        self.active.set(false);
    }
}
impl WindowPresentation for Borrowed<'_> {
    fn render(
        &mut self,
        canvas: &Canvas,
        fonts: &FontContext,
        width: f32,
        height: f32,
        state: RenderState,
    ) -> GuiResult<Option<LogicalSize<f64>>> {
        self.content.render(canvas, fonts, width, height, state)
    }

    fn ime_allowed(&self) -> bool {
        self.content.ime_allowed()
    }

    fn ime_cursor_area(&self) -> Option<ImeCursorArea> {
        self.content.ime_cursor_area()
    }

    fn resized(&mut self, size: LogicalSize<f64>, scale: f64) -> bool {
        self.content.resized(size, scale)
    }

    fn scale_factor_changed(&mut self, size: LogicalSize<f64>, scale: f64) -> bool {
        self.content.scale_factor_changed(size, scale)
    }
}
impl Borrowed<'_> {
    fn update(&mut self) -> WidgetUpdate<Command> {
        WidgetUpdate {
            needs_redraw: true,
            message: self.content.command.take(),
        }
    }
}
impl WindowContent for Borrowed<'_> {
    type Command = Command;

    fn handle_event(&mut self, _: WidgetEvent<'_>) -> WidgetUpdate<Command> {
        self.update()
    }

    fn popup_result(&mut self, _result: &crate::PopupResult) -> WidgetUpdate<Command> {
        self.update()
    }

    fn handle_accessibility_action(
        &mut self,
        _: &[usize],
        _: &ActionRequest,
    ) -> WidgetUpdate<Command> {
        self.update()
    }
}

struct App {
    content: Option<Content>,
    borrowed: Cell<bool>,
}
impl App {
    fn new() -> Self {
        Self {
            content: Some(Content {
                command: Some(Command::Close),
                geometry: None,
            }),
            borrowed: Cell::new(false),
        }
    }
}
impl Application for App {
    type Command = Command;
    type Content<'a> = Borrowed<'a>;

    fn content(&self, key: WindowKey) -> Option<&dyn WindowPresentation> {
        (key == OWNER).then_some(())?;
        self.content
            .as_ref()
            .map(|content| content as &dyn WindowPresentation)
    }

    fn content_mut(&mut self, key: WindowKey) -> Option<Borrowed<'_>> {
        (key == OWNER).then_some(())?;
        let content = self.content.as_mut()?;
        assert!(!self.borrowed.replace(true));
        Some(Borrowed {
            content,
            active: &self.borrowed,
        })
    }

    fn apply_window_update(&mut self, update: WidgetUpdate<Command>) -> bool {
        assert!(
            !self.borrowed.get(),
            "command effects must run after the content adapter is released"
        );

        if update.message == Some(Command::Close) {
            self.content = None;
        }

        update.needs_redraw
    }

    fn windows(&self) -> Vec<WindowDefinition> {
        Vec::new()
    }

    fn take_global_redraw_request(&mut self) -> bool {
        false
    }

    fn on_window_opened(&mut self, _: WindowKey, _: &dyn Window) -> GuiResult<()> {
        Ok(())
    }

    fn on_window_close_requested(&mut self, _: WindowKey) -> bool {
        false
    }

    fn on_window_closed(&mut self, _: WindowKey) {}

    fn on_system_theme_changed(&mut self, _: Option<Theme>) {}
}

#[derive(Clone, Copy)]
enum Input {
    Event,
    Popup,
    Accessibility,
}
const INPUTS: [Input; 3] = [Input::Event, Input::Popup, Input::Accessibility];

fn deliver(app: &mut App, key: WindowKey, input: Input) -> bool {
    match input {
        Input::Event => dispatch_window_event(app, key, WidgetEvent::Focused(true)),
        Input::Popup => dispatch_popup_result(
            app,
            key,
            &PopupResult::new(PopupSourceId::new(), PopupValue::Menu(0)),
        ),
        Input::Accessibility => dispatch_accessibility_action(
            app,
            key,
            &[],
            &ActionRequest {
                action: Action::Click,
                target_tree: TreeId::ROOT,
                target_node: NodeId(1),
                data: None,
            },
        ),
    }
}

#[test]
fn input_popup_and_accessibility_effects_can_remove_their_content_after_delivery() {
    for input in INPUTS {
        let mut app = App::new();
        assert!(deliver(&mut app, OWNER, input));
        assert!(app.content.is_none());
        assert!(!app.borrowed.get());
    }
}

#[test]
fn missing_content_never_consumes_another_windows_command_or_requests_redraw() {
    for input in INPUTS {
        let mut app = App::new();
        assert!(!deliver(&mut app, MISSING, input));
        assert!(app.content.is_some());
        assert_eq!(
            app.content.as_ref().and_then(|content| content.command),
            Some(Command::Close)
        );
        assert!(!ime_allowed(&app, MISSING));
        assert!(ime_allowed(&app, OWNER));
        assert!(ime_cursor_area(&app, MISSING).is_none());
        assert_eq!(cursor_icon(&app, MISSING), CursorIcon::Default);
        let request = frame_request(&app, MISSING);
        let idle = FrameRequest::default();
        assert_eq!(request.animation, idle.animation);
        assert_eq!(request.deadline, idle.deadline);
    }
}

#[test]
fn resize_and_scale_changes_publish_content_geometry_and_release_the_adapter() {
    let mut app = App::new();
    // Logical dimensions change while moving a same-sized physical surface
    // between 100% and 200% monitors; retain both samples and their scale inputs.
    let original = LogicalSize::new(640.0, 480.0);
    let scaled = LogicalSize::new(320.0, 240.0);
    resized(&mut app, OWNER, original, 1.0);
    assert!(!app.borrowed.get());
    assert_eq!(
        app.content.as_ref().and_then(|content| content.geometry),
        Some((original, 1.0))
    );
    scale_factor_changed(&mut app, OWNER, scaled, 2.0);
    assert!(!app.borrowed.get());
    assert_eq!(
        app.content.as_ref().and_then(|content| content.geometry),
        Some((scaled, 2.0))
    );
    resized(&mut app, MISSING, original, 1.0);
    assert_eq!(
        app.content.as_ref().and_then(|content| content.geometry),
        Some((scaled, 2.0))
    );
}
