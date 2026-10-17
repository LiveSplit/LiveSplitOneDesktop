//! Owns the complete existing WindowWidget implementation for the layout editor.
//! Controller, synchronization and popup policies stay in sibling implementations.
//! UI-thread callbacks drain popup actions at their existing entry points; settings
//! synchronization keeps its original input/render/accessibility order. IME delegation
//! and theme refresh remain with the window.

use livesplit_gui::{
    AccessibilityBuilder, AccessibilityTreeState, FrameRequest, GuiResult, WindowDefinition,
    accesskit::ActionRequest,
    skia_safe::{Canvas, FontMgr, Rect},
    widgets::{Widget, WidgetEvent, WidgetUpdate},
    winit::{cursor::CursorIcon, dpi::LogicalSize, window::WindowAttributes},
};

use super::{LayoutEditorAction, LayoutEditorWindow};
use crate::{
    localization::{Label, resolve_current},
    windows::{
        AppCommand, LAYOUT_EDITOR_WINDOW_KEY, WindowWidget, current_window_theme,
        with_main_window_icon,
    },
};

impl WindowWidget for LayoutEditorWindow {
    fn definition(&self) -> WindowDefinition {
        WindowDefinition::new(
            LAYOUT_EDITOR_WINDOW_KEY,
            with_main_window_icon(
                WindowAttributes::default()
                    .with_title(resolve_current(Label::LayoutEditorTitle))
                    .with_resizable(true)
                    .with_surface_size(LogicalSize::new(500.0, 700.0))
                    .with_min_surface_size(LogicalSize::new(400.0, 325.0)),
            ),
        )
        .theme(current_window_theme())
    }

    fn handle_event(&mut self, event: WidgetEvent<'_>) -> WidgetUpdate<AppCommand> {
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

        let mouse_input_window = match &event {
            WidgetEvent::MouseInput { window, .. } => Some(*window),
            _ => None,
        };
        let update = self.root.handle_event(event);

        if let Some(action) = update.message {
            return if action == LayoutEditorAction::OpenAddComponentMenu {
                WidgetUpdate::redraw_if(
                    mouse_input_window.is_some_and(|window| self.open_add_component_menu(window)),
                )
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

    fn frame_request(&self) -> FrameRequest {
        self.root.frame_request()
    }

    fn render(
        &mut self,
        canvas: &Canvas,
        font_manager: &FontMgr,
        width: f32,
        height: f32,
        render_state: livesplit_gui::widgets::RenderState,
    ) -> GuiResult<Option<LogicalSize<f64>>> {
        self.apply_pending_popup_actions();
        self.apply_pending_setting_controls();
        self.root
            .render(canvas, font_manager, width, height, render_state)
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

    fn accessibility_tree(
        &mut self,
        window_title: &str,
        font_manager: &FontMgr,
        width: f32,
        height: f32,
    ) -> GuiResult<AccessibilityTreeState> {
        self.apply_pending_popup_actions();
        self.apply_pending_setting_controls();
        self.root
            .layout(font_manager, Rect::from_xywh(0.0, 0.0, width, height))?;
        let mut builder =
            AccessibilityBuilder::new(window_title, Rect::from_xywh(0.0, 0.0, width, height));
        let mut path = Vec::new();
        let mut nodes = Vec::new();
        self.root
            .append_accessibility(&mut builder, &mut path, &mut nodes);
        Ok(builder.finish(nodes))
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> WidgetUpdate<AppCommand> {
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

    fn theme_changed(&mut self) {
        self.settings_tab.set_items([
            resolve_current(Label::Layout),
            resolve_current(Label::Component),
        ]);
        self.rebuild_root();
    }
}
