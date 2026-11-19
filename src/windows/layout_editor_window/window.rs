//! Owns layout-editor presentation queries and typed window-event results.
//! Controller, synchronization and popup policies stay in sibling implementations.
//! UI-thread input callbacks apply popup results and synchronize settings before
//! painting. Rendering and accessibility queries do not consume results. IME delegation
//! and theme refresh remain with the window.

use crate::{
    localization::{Label, resolve},
    window_commands::LayoutEditorWindowCommand,
    windows::{
        LAYOUT_EDITOR_WINDOW_KEY, WindowContent, WindowWidget,
        layout_editor_window::{LayoutEditorWindow, view::layout_editor_root},
        main_window_icon,
    },
};
use livesplit_gui::{
    AccessibilityBuilder, AccessibilityTreeState, EditingContext, FontContext, FrameRequest,
    GuiResult, NativeSwitches, NativeTextBodies, WindowDefinition, WindowTheme,
    accesskit::ActionRequest,
    dpi::LogicalSize,
    graphics::{Canvas, Rect},
    input::CursorIcon,
    widgets::{Event, RenderState, Update, Widget},
};

impl WindowContent for LayoutEditorWindow {
    fn definition(&self, theme: Option<WindowTheme>) -> WindowDefinition {
        WindowDefinition::new(
            LAYOUT_EDITOR_WINDOW_KEY,
            resolve(Label::LayoutEditorTitle, self.language.get()),
        )
        .icon(main_window_icon())
        .resizable(true)
        .surface_size(LogicalSize::new(500.0, 700.0))
        .min_surface_size(LogicalSize::new(400.0, 325.0))
        .theme(theme)
    }

    fn accessibility_tree(
        &mut self,
        window_title: &str,
        fonts: &FontContext,
        width: f32,
        height: f32,
    ) -> GuiResult<AccessibilityTreeState> {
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

    fn present_native_switches(&mut self, switches: NativeSwitches<'_>) {
        // Presentation only collects painted toggle tracks; toggles return no
        // update for it, and no settings synchronization may run per paint.
        let _ = self.root.handle_event(switches.event());
    }

    fn present_native_text(&mut self, bodies: NativeTextBodies<'_>) {
        // Presentation only collects painted text field bodies; fields return
        // no update for it, and no synchronization may run per paint.
        let _ = self.root.handle_event(bodies.event());
    }

    fn render(
        &mut self,
        canvas: &Canvas,
        fonts: &FontContext,
        width: f32,
        height: f32,
        render_state: RenderState,
    ) -> GuiResult<Option<LogicalSize<f64>>> {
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

    fn editing(&self) -> Option<EditingContext> {
        self.root.editing()
    }

    fn cursor_icon(&self) -> CursorIcon {
        self.root.cursor_icon()
    }

    fn theme_changed(&mut self) {
        self.settings_tab.set_items([
            resolve(Label::Layout, self.language.get()),
            resolve(Label::Component, self.language.get()),
        ]);
        // Reuse the selection, menu sources and settings slot. The rail, list,
        // tabs and footer also have appearance-dependent styles of their own.
        self.root.replace_preserving_focus(layout_editor_root(
            self.action_buttons.clone(),
            self.component_list.clone(),
            self.settings_tab.clone(),
            self.settings_panel.clone(),
            self.language.clone(),
            self.appearance.clone(),
            &self.controls.popups,
        ));
        self.rebuild_root();
    }
}

impl WindowWidget for LayoutEditorWindow {
    type Command = LayoutEditorWindowCommand;

    fn handle_event(&mut self, event: Event<'_>) -> Update<LayoutEditorWindowCommand> {
        if let Event::PopupResult(result) = &event
            && self.apply_popup_result(result)
        {
            return Update::redraw();
        }

        let sync_settings = !matches!(
            event,
            Event::CursorMoved { .. }
                | Event::CursorLeft
                | Event::MouseInput { .. }
                | Event::MouseWheel { .. }
        );

        let update = self.root.handle_event(event);

        if let Some(action) = update.message {
            return self.handle_action(action);
        }

        self.apply_non_action_update(
            Update {
                needs_redraw: update.needs_redraw,
                message: None,
                scroll_request: update.scroll_request,
            },
            sync_settings,
        )
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> Update<LayoutEditorWindowCommand> {
        let update = self.root.handle_accessibility_action(path, request);

        if let Some(action) = update.message {
            return self.handle_action(action);
        }

        self.apply_non_action_update(
            Update {
                needs_redraw: update.needs_redraw,
                message: None,
                scroll_request: update.scroll_request,
            },
            true,
        )
    }
}
