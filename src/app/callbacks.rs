//! Owns the complete existing Application adapter for the framework.
//! Command/workflow policy, preference changes and logical lifecycle helpers stay
//! in sibling implementations. UI-thread callbacks preserve queued-command draining,
//! background adoption, key-sorted window enumeration, widget/input/frame/render/IME/
//! accessibility routing and redraw aggregation without new dispatch or allocation.

use livesplit_gui::{
    Application, FontContext, FrameRequest, GuiResult, WindowDefinition, WindowKey,
    accesskit::ActionRequest,
    skia_safe::Canvas,
    widgets::{WidgetEvent, WidgetUpdate},
    winit::{
        cursor::CursorIcon,
        dpi::LogicalSize,
        event::{ElementState, Ime, KeyEvent, MouseButton, MouseScrollDelta},
        keyboard::ModifiersState,
        window::Theme,
    },
};

use super::LiveSplitOne;
use crate::{
    timer_command_sink::PendingMainWindowCommand,
    windows::{
        LAYOUT_EDITOR_WINDOW_KEY, MAIN_WINDOW_KEY, MainWindowAction, MainWindowWorkflow,
        MainWindowWorkflowState, WindowContent,
    },
};

impl Application for LiveSplitOne {
    fn on_background_ready(&mut self, executor: livesplit_gui::BackgroundExecutor) {
        if let Some(main) = &mut self.main_window {
            main.enable_background(executor.clone());
        }
        self.background = Some(executor);
    }

    fn on_wake_ready(&mut self, wake: livesplit_gui::WakeHandle) {
        self.pending_main_window_commands.bind_wake(wake);
    }

    fn on_fonts_ready(&mut self, fonts: &FontContext) {
        if let Some(main) = &mut self.main_window {
            main.set_fonts(fonts.clone());
        }
        self.fonts = Some(fonts.clone());
    }

    fn on_background_work(&mut self) {
        if let Some(main) = &mut self.main_window {
            self.global_redraw_requested |= main.on_background_work();
        }
        if let Some(editor) = &mut self.splits_editor {
            let (changed, prepared) = editor.take_background_result();
            self.global_redraw_requested |= changed;
            if let Some(prepared) = prepared
                && let Some(main) = &mut self.main_window
            {
                let runtime = main.adopt_auto_splitter(prepared);
                editor.adopt_auto_splitter(runtime);
            }
        }
    }

    fn hardware_acceleration(&self) -> bool {
        self.ui_state.startup_hardware_acceleration
    }

    fn take_global_redraw_request(&mut self) -> bool {
        let mut needs_redraw = std::mem::take(&mut self.global_redraw_requested);

        for command in self.pending_main_window_commands.drain() {
            needs_redraw = true;
            match command {
                PendingMainWindowCommand::Reset {
                    save_attempt,
                    completion,
                } => {
                    if !self.window_has_open_dialog(MAIN_WINDOW_KEY) {
                        self.begin_main_window_workflow_state(MainWindowWorkflowState {
                            workflow: MainWindowWorkflow::Reset,
                            update_times: save_attempt,
                            reset_performed: false,
                            reset_completion: Some(completion),
                        });
                    }
                }
                PendingMainWindowCommand::PreviousComparison => {
                    needs_redraw |=
                        self.perform_main_window_action(MainWindowAction::PreviousComparison);
                }
                PendingMainWindowCommand::NextComparison => {
                    needs_redraw |=
                        self.perform_main_window_action(MainWindowAction::NextComparison);
                }
                PendingMainWindowCommand::SetComparison(comparison) => {
                    needs_redraw |= self
                        .perform_main_window_action(MainWindowAction::SetComparison(comparison));
                }
                PendingMainWindowCommand::ToggleTimingMethod => {
                    needs_redraw |=
                        self.perform_main_window_action(MainWindowAction::ToggleTimingMethod);
                }
                PendingMainWindowCommand::SetTimingMethod(method) => {
                    needs_redraw |=
                        self.perform_main_window_action(MainWindowAction::SetTimingMethod(method));
                }
            }
        }

        needs_redraw || std::mem::take(&mut self.global_redraw_requested)
    }

    fn on_window_popup_state_changed(&mut self, key: WindowKey) -> bool {
        self.dispatch_popup_state_changed(key)
    }

    fn windows(&self) -> Vec<WindowDefinition> {
        // Read the live selection once so existing windows and newly opened
        // dialogs use the same preview (or restored) native-theme preference.
        let theme = self.ui_state.selected_theme.to_window_theme();
        let mut windows = Vec::new();
        if let Some(window) = self.main_window.as_ref() {
            windows.push(window.definition(theme));
        }
        if let Some(window) = self.splits_editor.as_ref() {
            windows.push(window.definition(theme));
        }
        if let Some(window) = self.layout_editor.as_ref() {
            windows.push(window.definition(theme));
        }
        if let Some(window) = self.settings_window.as_ref() {
            windows.push(window.definition(theme));
        }
        if let Some(window) = self.about_window.as_ref() {
            windows.push(window.definition(theme));
        }
        windows.extend(self.dialogs.values().map(|window| window.definition(theme)));
        windows.sort_by_key(|window| window.key.raw());
        windows
    }

    fn on_window_close_requested(&mut self, key: WindowKey) -> bool {
        if key == MAIN_WINDOW_KEY {
            self.begin_main_window_workflow(MainWindowWorkflow::Exit);
            false
        } else if key == LAYOUT_EDITOR_WINDOW_KEY {
            self.close_layout_editor(false);
            true
        } else {
            self.close_window(key);
            true
        }
    }

    fn on_window_opened(
        &mut self,
        _key: WindowKey,
        _window: &dyn livesplit_gui::winit::window::Window,
    ) -> GuiResult<()> {
        Ok(())
    }

    fn on_window_closed(&mut self, key: WindowKey) {
        self.close_window(key);
    }

    fn on_system_theme_changed(&mut self, theme: Option<Theme>) {
        self.sync_system_theme(theme);
    }

    fn on_window_focused(&mut self, key: WindowKey, focused: bool) -> bool {
        self.dispatch_window_event(key, WidgetEvent::Focused(focused))
    }

    fn on_window_modifiers_changed(&mut self, key: WindowKey, modifiers: ModifiersState) {
        let _ = self.dispatch_window_event(key, WidgetEvent::ModifiersChanged(modifiers));
    }

    fn on_window_cursor_moved(
        &mut self,
        key: WindowKey,
        window: &dyn livesplit_gui::winit::window::Window,
        position: livesplit_gui::skia_safe::Point,
    ) -> bool {
        self.dispatch_window_event(key, WidgetEvent::CursorMoved { position, window })
    }

    fn on_window_cursor_left(&mut self, key: WindowKey) -> bool {
        self.dispatch_window_event(key, WidgetEvent::CursorLeft)
    }

    fn on_window_frame(
        &mut self,
        key: WindowKey,
        window: &dyn livesplit_gui::winit::window::Window,
        now: std::time::Instant,
    ) -> bool {
        self.dispatch_window_event(key, WidgetEvent::Frame { now, window })
    }

    fn window_frame_request(&self, key: WindowKey) -> FrameRequest {
        self.window(key)
            .map(|window| window.frame_request())
            .unwrap_or_default()
    }

    fn on_window_mouse_input(
        &mut self,
        key: WindowKey,
        window: &dyn livesplit_gui::winit::window::Window,
        position: Option<livesplit_gui::skia_safe::Point>,
        state: ElementState,
        button: MouseButton,
    ) -> bool {
        self.dispatch_window_event(
            key,
            WidgetEvent::MouseInput {
                state,
                button,
                position,
                window,
            },
        )
    }

    fn on_window_mouse_wheel(&mut self, key: WindowKey, delta: &MouseScrollDelta) -> bool {
        self.dispatch_window_event(key, WidgetEvent::MouseWheel(delta))
    }

    fn on_window_keyboard_input(&mut self, key: WindowKey, event: &KeyEvent) -> bool {
        self.dispatch_window_event(key, WidgetEvent::KeyboardInput(event))
    }

    fn on_window_ime(&mut self, key: WindowKey, event: Ime) -> bool {
        self.dispatch_window_event(key, WidgetEvent::Ime(event))
    }

    fn on_window_resized(
        &mut self,
        key: WindowKey,
        size: LogicalSize<f64>,
        scale_factor: f64,
    ) -> GuiResult<()> {
        let needs_redraw = self
            .window_mut(key)
            .is_some_and(|window| window.resized(size, scale_factor));
        self.global_redraw_requested |= needs_redraw;
        Ok(())
    }

    fn on_window_scale_factor_changed(
        &mut self,
        key: WindowKey,
        size: LogicalSize<f64>,
        scale_factor: f64,
    ) -> GuiResult<()> {
        let needs_redraw = self
            .window_mut(key)
            .is_some_and(|window| window.scale_factor_changed(size, scale_factor));
        self.global_redraw_requested |= needs_redraw;
        Ok(())
    }

    fn render_window(
        &mut self,
        key: WindowKey,
        canvas: &Canvas,
        fonts: &FontContext,
        width: f32,
        height: f32,
        render_state: livesplit_gui::widgets::RenderState,
    ) -> GuiResult<Option<livesplit_gui::winit::dpi::LogicalSize<f64>>> {
        self.window_mut(key)
            .map(|window| window.render(canvas, fonts, width, height, render_state))
            .unwrap_or(Ok(None))
    }

    fn ime_allowed(&self, key: WindowKey) -> bool {
        self.window(key).is_some_and(|window| window.ime_allowed())
    }

    fn ime_cursor_area(&self, key: WindowKey) -> Option<livesplit_gui::ImeCursorArea> {
        self.window(key).and_then(|window| window.ime_cursor_area())
    }

    fn cursor_icon(&self, key: WindowKey) -> CursorIcon {
        self.window(key)
            .map_or(CursorIcon::Default, |window| window.cursor_icon())
    }

    fn accessibility_tree(
        &mut self,
        key: WindowKey,
        window: &dyn livesplit_gui::winit::window::Window,
        fonts: &FontContext,
        width: f32,
        height: f32,
    ) -> Option<livesplit_gui::AccessibilityTreeState> {
        self.window_mut(key).and_then(|window_widget| {
            window_widget
                .accessibility_tree(&window.title(), fonts, width, height)
                .ok()
        })
    }

    fn on_accessibility_action(
        &mut self,
        key: WindowKey,
        path: &[usize],
        request: ActionRequest,
    ) -> bool {
        let update = self
            .window_mut(key)
            .map(|window| window.dispatch_accessibility_action(path, &request))
            .unwrap_or_else(WidgetUpdate::none);
        self.apply_update(update)
    }
}
