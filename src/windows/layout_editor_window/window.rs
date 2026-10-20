//! Owns layout-editor presentation queries and typed window-event results.
//! Controller, synchronization and popup policies stay in sibling implementations.
//! UI-thread callbacks drain popup actions at their existing entry points; settings
//! synchronization keeps its original input/render/accessibility order. IME delegation
//! and theme refresh remain with the window.

use livesplit_gui::{
    AccessibilityBuilder, AccessibilityTreeState, FontContext, FrameRequest, GuiResult,
    WindowDefinition,
    accesskit::ActionRequest,
    skia_safe::{Canvas, Rect},
    widgets::{Widget, WidgetEvent, WidgetUpdate},
    winit::{
        cursor::CursorIcon,
        dpi::LogicalSize,
        window::{Theme, WindowAttributes},
    },
};

use super::{LayoutEditorCommand, LayoutEditorWindow};
use crate::{
    localization::{Label, resolve},
    window_commands::LayoutEditorWindowCommand,
    windows::{LAYOUT_EDITOR_WINDOW_KEY, WindowContent, WindowWidget, with_main_window_icon},
};

impl WindowContent for LayoutEditorWindow {
    fn definition(&self, theme: Option<Theme>) -> WindowDefinition {
        WindowDefinition::new(
            LAYOUT_EDITOR_WINDOW_KEY,
            with_main_window_icon(
                WindowAttributes::default()
                    .with_title(resolve(Label::LayoutEditorTitle, self.language.get()))
                    .with_resizable(true)
                    .with_surface_size(LogicalSize::new(500.0, 700.0))
                    .with_min_surface_size(LogicalSize::new(400.0, 325.0)),
            ),
        )
        .theme(theme)
    }

    fn accessibility_tree(
        &mut self,
        window_title: &str,
        fonts: &FontContext,
        width: f32,
        height: f32,
    ) -> GuiResult<AccessibilityTreeState> {
        self.apply_pending_popup_actions();
        self.apply_pending_setting_controls();
        self.root
            .layout(fonts, Rect::from_xywh(0.0, 0.0, width, height))?;
        let mut builder =
            AccessibilityBuilder::new(window_title, Rect::from_xywh(0.0, 0.0, width, height));
        let mut path = Vec::new();
        let mut nodes = Vec::new();
        self.root
            .append_accessibility(&mut builder, &mut path, &mut nodes);
        Ok(builder.finish(nodes))
    }
}

impl livesplit_gui::WindowPresentation for LayoutEditorWindow {
    fn frame_request(&self) -> FrameRequest {
        self.root.frame_request()
    }

    fn render(
        &mut self,
        canvas: &Canvas,
        fonts: &FontContext,
        width: f32,
        height: f32,
        render_state: livesplit_gui::widgets::RenderState,
    ) -> GuiResult<Option<LogicalSize<f64>>> {
        self.apply_pending_popup_actions();
        self.apply_pending_setting_controls();
        self.root
            .render(canvas, fonts, width, height, render_state)
            .map(|()| None)
    }

    fn ime_allowed(&self) -> bool {
        self.root.ime_allowed()
    }

    fn ime_cursor_area(&self) -> Option<livesplit_gui::ImeCursorArea> {
        self.root.ime_cursor_area()
    }

    fn cursor_icon(&self) -> CursorIcon {
        self.root.cursor_icon()
    }

    fn theme_changed(&mut self) {
        self.settings_tab.set_items([
            resolve(Label::Layout, self.language.get()),
            resolve(Label::Component, self.language.get()),
        ]);
        self.rebuild_root();
    }
}

impl WindowWidget for LayoutEditorWindow {
    type Command = LayoutEditorWindowCommand;

    fn handle_event(&mut self, event: WidgetEvent<'_>) -> WidgetUpdate<LayoutEditorWindowCommand> {
        self.apply_pending_popup_actions();

        let sync_settings = !matches!(
            event,
            WidgetEvent::CursorMoved { .. }
                | WidgetEvent::CursorLeft
                | WidgetEvent::MouseInput { .. }
                | WidgetEvent::MouseWheel(_)
        );

        match &event {
            WidgetEvent::CursorMoved { position, .. } => {
                self.cursor_position = Some(*position);
            }
            WidgetEvent::CursorLeft => {
                self.cursor_position = None;
            }
            _ => {}
        }

        let menu_input_window = match &event {
            WidgetEvent::MouseInput { window, .. } => Some((*window, false)),
            WidgetEvent::ContextMenu { window } => Some((*window, true)),
            _ => None,
        };
        let update = self.root.handle_event(event);

        if let Some(action) = update.message {
            return if action.command == LayoutEditorCommand::OpenAddComponentMenu {
                WidgetUpdate::redraw_if(menu_input_window.is_some_and(|(window, keyboard)| {
                    self.open_add_component_menu(window, keyboard)
                }))
            } else {
                self.handle_action(action)
            };
        }

        self.apply_non_action_update(
            WidgetUpdate {
                needs_redraw: update.needs_redraw,
                message: None,
            },
            sync_settings,
        )
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> WidgetUpdate<LayoutEditorWindowCommand> {
        self.apply_pending_popup_actions();
        let update = self.root.handle_accessibility_action(path, request);
        if let Some(action) = update.message {
            return self.handle_action(action);
        }

        self.apply_non_action_update(
            WidgetUpdate {
                needs_redraw: update.needs_redraw,
                message: None,
            },
            true,
        )
    }
}
