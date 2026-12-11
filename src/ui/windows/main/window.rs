//! Owns MainWindow's event callbacks and command-independent presentation contract.
//! Menu, file, timer, hotkey and geometry policies stay in sibling implementations,
//! and the timer view owns drawing and its layout/image-cache ordering. The UI
//! thread invokes these callbacks, which also own demand-driven timer frames,
//! alpha-capable creation, scroll input and passive resize handling on every
//! target.

use crate::{
    localization::Label,
    storage::config::Config,
    ui::{
        commands::MainWindowCommand,
        windows::{
            MAIN_WINDOW_KEY, WindowContent, WindowWidget,
            main::{MainWindow, geometry::Pointer},
            main_window_icon,
        },
    },
};
use livesplit_core::TimerPhase;
use livesplit_gui::{
    AccessibilityBuilder, AccessibilityTreeState, FontContext, FrameRequest, GuiResult,
    WindowDefinition, WindowLevel, WindowTheme,
    accessibility::context_menu_button,
    accesskit::{Action, ActionRequest},
    context_menu_mouse_requested, diagnostics,
    dpi::LogicalSize,
    graphics::{Canvas, Rect, WindowFrame, text::TextAntialiasing},
    input::{CursorIcon, ElementState, MouseButton},
    widgets::{Event, RenderState, Update},
};

// The timer surface is the sole focus target, including after popup dismissal.
// Its identity is independent of the layout and of each menu's selection map.
const MENU_PATH: &[usize] = &[0];

impl WindowContent for MainWindow {
    fn definition(&self, _theme: Option<WindowTheme>) -> WindowDefinition {
        // The timer has no native decorations and keeps the OS theme default.
        // Layout colors belong to its content, independent of editor chrome.
        WindowDefinition::new(MAIN_WINDOW_KEY, self.resolve(Label::MainWindowTitle))
            .icon(main_window_icon())
            .decorations(false)
            .resizable(true)
            .surface_size(self.shared_layout.window_size())
            // Layout backgrounds can change alpha while the window is open. Ask
            // for an alpha-capable surface at creation even if the initial layout
            // is opaque; the runner selects the supported native presentation path.
            .transparent(true)
            // The timer is often captured and rescaled for streams and videos,
            // where subpixel color fringes would show; keep its text grayscale.
            .text_antialiasing(TextAntialiasing::Grayscale)
            .window_level(
                if !self.always_on_top_suspended && self.config.read(Config::always_on_top) {
                    WindowLevel::AlwaysOnTop
                } else {
                    WindowLevel::Normal
                },
            )
    }

    fn accessibility_tree(
        &mut self,
        window_title: &str,
        _fonts: &FontContext,
        width: f32,
        height: f32,
    ) -> GuiResult<AccessibilityTreeState> {
        let bounds = Rect::from_xywh(0.0, 0.0, width, height);
        let mut builder = AccessibilityBuilder::new(window_title, bounds);
        let Some(mut button) = context_menu_button(self.resolve(Label::TimerMenu), bounds) else {
            return Ok(builder.finish(Vec::new()));
        };

        button.set_expanded(self.context_menu_expanded());
        button.add_action(Action::Expand);
        button.add_action(Action::Collapse);
        let id = builder.push_node(MENU_PATH, button, Vec::new());
        builder.set_focus(id);
        Ok(builder.finish(vec![id]))
    }
}

impl livesplit_gui::WindowPresentation for MainWindow {
    fn frame_request(&self) -> FrameRequest {
        FrameRequest::new(self.view.animates(), self.menu.open_deadline())
    }

    fn render(
        &mut self,
        canvas: &Canvas,
        fonts: &FontContext,
        width: f32,
        height: f32,
        state: RenderState,
    ) -> GuiResult<Option<LogicalSize<f64>>> {
        self.render_frame(WindowFrame::new(canvas, 0), fonts, width, height, state)
    }

    fn render_frame(
        &mut self,
        frame: WindowFrame<'_>,
        fonts: &FontContext,
        width: f32,
        height: f32,
        _render_state: RenderState,
    ) -> GuiResult<Option<LogicalSize<f64>>> {
        let lang = self
            .config
            .read(|config| Self::configured_language(config, &self.languages.automatic));
        let recommended_size = self.view.render(
            frame,
            fonts,
            &self.shared_layout,
            &self.timer,
            lang,
            [width, height],
        );

        if let Some([width, height]) = recommended_size {
            let requested_size = LogicalSize::new(width.max(1.0) as f64, height.max(1.0) as f64);
            self.set_programmatic_window_size(requested_size);
        }

        let requested_size = self.shared_layout.window_size();
        let current_size = LogicalSize::new(width as f64, height as f64);
        Ok((requested_size.width.round() != current_size.width.round()
            || requested_size.height.round() != current_size.height.round())
        .then_some(requested_size))
    }

    fn ime_allowed(&self) -> bool {
        false
    }

    fn ime_cursor_area(&self) -> Option<livesplit_gui::ImeCursorArea> {
        None
    }

    fn cursor_icon(&self) -> CursorIcon {
        self.pointer
            .and_then(|pointer| pointer.resize_direction)
            .map(Into::into)
            .unwrap_or(CursorIcon::Default)
    }

    fn resized(&mut self, size: LogicalSize<f64>, scale_factor: f64) -> bool {
        if self.size_sync.resized(size, scale_factor) {
            self.shared_layout.sync_window_size(size)
        } else {
            self.shared_layout.set_window_size(size, scale_factor)
        }
    }

    fn scale_factor_changed(&mut self, size: LogicalSize<f64>, _scale_factor: f64) -> bool {
        // Moving the window between monitors can change the logical size
        // reported for the exact same physical window. Treat that as a passive
        // synchronization so we don't immediately "correct" it back and cause a
        // spurious resize during the monitor handoff.
        self.size_sync.scale_factor_changed();
        self.shared_layout.sync_window_size(size)
    }
}

impl MainWindow {
    /// Whether the timer window should disregard mouse actions right now.
    ///
    /// Paused and ended runs deliberately stop ignoring the mouse: the runner
    /// still needs the context menu and the window can be manipulated once
    /// timing is not actively advancing. Reading the lock only happens for
    /// actual mouse events, never for frame or keyboard input.
    fn ignores_mouse_input(&self) -> bool {
        let ignore = self.config.read(Config::ignore_mouse_while_running);
        let phase = self
            .timer
            .read()
            .expect("timer lock should not be poisoned")
            .current_phase();
        mouse_ignored(ignore, phase)
    }
}

fn mouse_ignored(ignore_while_running: bool, phase: TimerPhase) -> bool {
    ignore_while_running && phase == TimerPhase::Running
}

impl WindowWidget for MainWindow {
    type Command = MainWindowCommand;

    fn handle_event(&mut self, event: Event<'_>) -> Update<MainWindowCommand> {
        match event {
            Event::PopupResult(result) => {
                self.apply_popup_result(result).unwrap_or_else(Update::none)
            }
            Event::Focused(false) | Event::WindowFocused(false) => {
                self.menu.take_request();
                self.split_scroll.clear();
                Update::none()
            }
            Event::ModifiersChanged(modifiers) => {
                self.keyboard.set_modifiers(modifiers);
                Update::none()
            }
            Event::Frame { window, .. } => {
                if self.menu.take_request() {
                    self.open_keyboard_context_menu(window);
                }
                Update::redraw()
            }
            Event::CursorMoved { position, window } => {
                self.pointer = Some(Pointer::over(window, position));
                Update::none()
            }
            Event::CursorLeft => {
                self.pointer = None;
                Update::none()
            }
            Event::KeyboardInput(event) => self.handle_focused_timer_hotkey(event),
            Event::ContextMenu { window } => {
                Update::redraw_if(self.open_keyboard_context_menu(window))
            }

            Event::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                window,
                ..
            } if !self.ignores_mouse_input() => {
                let resize_direction = self.pointer.and_then(|pointer| pointer.resize_direction);
                let result = if let Some(direction) = resize_direction {
                    window.drag_resize_window(direction)
                } else {
                    window.drag_window()
                };

                if let Err(error) = result {
                    diagnostics::report(format_args!(
                        "Cannot begin timer window drag/resize: {error}"
                    ));
                }

                Update::none()
            }

            Event::MouseInput {
                state,
                button,
                window,
                position,
                ..
            } if !self.ignores_mouse_input() && context_menu_mouse_requested(state, button) => {
                Update::redraw_if(self.open_context_menu(window, position))
            }
            Event::MouseWheel { .. } if self.ignores_mouse_input() => {
                self.split_scroll.clear();
                Update::none()
            }
            Event::MouseWheel { delta, phase, .. } => {
                let steps = self.split_scroll.steps(delta, phase);

                for _ in 0..steps.unsigned_abs() {
                    if steps > 0 {
                        self.shared_layout.scroll_up();
                    } else {
                        self.shared_layout.scroll_down();
                    }
                }

                Update::redraw_if(steps != 0)
            }
            _ => Update::none(),
        }
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> Update<MainWindowCommand> {
        Update::redraw_if(path == MENU_PATH && self.handle_context_menu_action(request.action))
    }
}
