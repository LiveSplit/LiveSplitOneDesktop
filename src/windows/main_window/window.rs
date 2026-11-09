//! Owns MainWindow's event callbacks and command-independent presentation contract.
//! Menu, file, timer, hotkey and geometry policies stay in sibling implementations.
//! The UI thread invokes these callbacks, which also own demand-driven timer frames,
//! layout/image-cache ordering, alpha-capable creation, focus suppression and
//! passive resize handling on every target.

use crate::{
    config::Config,
    localization::Label,
    platform::input::should_ignore_focus_event,
    window_commands::MainWindowCommand,
    windows::{
        MAIN_WINDOW_KEY, WindowContent, WindowWidget, main_window::MainWindow,
        with_main_window_icon,
    },
};
use livesplit_gui::{
    AccessibilityBuilder, AccessibilityTreeState, FontContext, FrameRequest, GuiResult,
    WindowDefinition,
    accesskit::ActionRequest,
    context_menu_mouse_requested, diagnostics,
    graphics::{Canvas, Rect, text::TextAntialiasing},
    widgets::{Event, RenderState, Update},
    winit::{
        cursor::CursorIcon,
        dpi::LogicalSize,
        event::{ElementState, MouseButton},
        window::{Theme, WindowAttributes, WindowLevel},
    },
};

impl WindowContent for MainWindow {
    fn definition(&self, _theme: Option<Theme>) -> WindowDefinition {
        // The timer has no native decorations and keeps the OS theme default.
        // Layout colors belong to its content, independent of editor chrome.
        WindowDefinition::new(
            MAIN_WINDOW_KEY,
            with_main_window_icon(
                WindowAttributes::default()
                    .with_title(self.resolve(Label::MainWindowTitle))
                    .with_decorations(false)
                    .with_resizable(true)
                    .with_surface_size(self.shared_layout.window_size()),
            ),
        )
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
        let builder =
            AccessibilityBuilder::new(window_title, Rect::from_xywh(0.0, 0.0, width, height));
        Ok(builder.finish(Vec::new()))
    }
}

impl livesplit_gui::WindowPresentation for MainWindow {
    fn frame_request(&self) -> FrameRequest {
        FrameRequest::new(self.layout_animates, None)
    }

    fn render(
        &mut self,
        canvas: &Canvas,
        _fonts: &FontContext,
        width: f32,
        height: f32,
        _render_state: RenderState,
    ) -> GuiResult<Option<LogicalSize<f64>>> {
        let render_width = width.max(1.0).round() as u32;
        let render_height = height.max(1.0).round() as u32;
        {
            let timer = self
                .timer
                .read()
                .expect("timer lock should not be poisoned");

            self.shared_layout.update_state(
                &mut self.layout_state,
                &mut self.image_cache,
                &timer.snapshot(),
                self.config
                    .read(|config| Self::configured_language(config, &self.automatic_language)),
            );
        }

        let output = self.renderer.render(
            canvas,
            _fonts,
            &self.layout_state,
            &self.image_cache,
            [render_width, render_height],
        );

        self.layout_animates = output.animation;
        // Collection is required; its count is not used for rendering decisions.
        let _ = self.image_cache.collect();

        if let Some([width, height]) = output.recommended_size {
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
        self.resize_direction
            .map(Into::into)
            .unwrap_or(CursorIcon::Default)
    }

    fn resized(&mut self, size: LogicalSize<f64>, scale_factor: f64) -> bool {
        if self.initial_resize_sync_pending {
            self.initial_resize_sync_pending = false;
            self.pending_programmatic_resize = None;
            return self.shared_layout.sync_window_size(size);
        }

        if self.pending_programmatic_resize.is_some_and(|pending| {
            Self::sizes_match_within_physical_pixel(pending, size, scale_factor)
        }) {
            self.pending_programmatic_resize = None;
            return self.shared_layout.sync_window_size(size);
        }

        self.shared_layout.set_window_size(size, scale_factor)
    }

    fn scale_factor_changed(&mut self, size: LogicalSize<f64>, _scale_factor: f64) -> bool {
        // Moving the window between monitors can change the logical size
        // reported for the exact same physical window. Treat that as a passive
        // synchronization so we don't immediately "correct" it back and cause a
        // spurious resize during the monitor handoff.
        self.pending_programmatic_resize = None;
        self.shared_layout.sync_window_size(size)
    }
}

impl WindowWidget for MainWindow {
    type Command = MainWindowCommand;

    fn handle_event(&mut self, event: Event<'_>) -> Update<MainWindowCommand> {
        if let Event::PopupResult(result) = &event
            && let Some(update) = self.apply_popup_result(result)
        {
            self.suppress_focus_loss_from_context_menu = false;
            return update;
        }

        match event {
            Event::Focused(focused) | Event::WindowFocused(focused) => {
                if !focused {
                    self.split_scroll.clear();
                }

                if should_ignore_focus_event(focused, self.suppress_focus_loss_from_context_menu) {
                    return Update::none();
                }

                self.set_focus_state(focused);
                Update::none()
            }
            Event::ModifiersChanged(modifiers) => {
                self.modifiers = modifiers;
                Update::none()
            }
            Event::Frame { .. } => Update::redraw(),
            Event::CursorMoved { position, window } => {
                self.cursor_position = Some(position);
                self.resize_direction = self.resize_direction_for(window, position);
                Update::none()
            }
            Event::CursorLeft => {
                self.cursor_position = None;
                self.resize_direction = None;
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
            } => {
                let result = if let Some(direction) = self.resize_direction {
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
            } if context_menu_mouse_requested(state, button) => {
                Update::redraw_if(self.open_context_menu(window, position))
            }
            Event::MouseWheel { delta, phase } => {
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
        _path: &[usize],
        _request: &ActionRequest,
    ) -> Update<MainWindowCommand> {
        Update::none()
    }
}
