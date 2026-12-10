//! Owns layout-editor presentation queries and typed window-event results.
//! Controller, synchronization and popup policies stay in sibling implementations.
//! UI-thread input callbacks apply popup results and synchronize settings before
//! painting. Rendering and accessibility queries do not consume results. IME delegation
//! and theme refresh remain with the window.

use crate::{
    localization::{Label, resolve},
    ui::{
        commands::LayoutEditorWindowCommand,
        windows::{
            LAYOUT_EDITOR_WINDOW_KEY, WindowContent, WindowWidget,
            editors::layout::{LayoutEditorWindow, view::layout_editor_root},
            main_window_icon,
        },
    },
};
use livesplit_gui::{
    WindowDefinition, WindowTheme,
    accesskit::ActionRequest,
    dpi::LogicalSize,
    widgets::{Event, Update, Widget},
};

impl LayoutEditorWindow {
    fn history_description(&self) -> &'static str {
        self.history.description(self.language.get())
    }
}

impl WindowContent for LayoutEditorWindow {
    fn definition(&self, theme: Option<WindowTheme>) -> WindowDefinition {
        WindowDefinition::new(
            LAYOUT_EDITOR_WINDOW_KEY,
            resolve(Label::LayoutEditorTitle, self.language.get()),
        )
        .navigation(self.history.availability())
        .icon(main_window_icon())
        .resizable(true)
        .surface_size(LogicalSize::new(500.0, 700.0))
        .min_surface_size(LogicalSize::new(400.0, 325.0))
        .theme(theme)
    }

    widget_accessibility!(root, description = history_description);
}

impl livesplit_gui::WindowPresentation for LayoutEditorWindow {
    widget_presentation!(root);

    fn theme_changed(&mut self) {
        self.save_panel();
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
        if let Event::Navigate(direction) = event {
            return self.navigate(direction).handled_key();
        }

        if let Event::PopupResult(result) = &event
            && self.apply_popup_result(result)
        {
            return Update::redraw();
        }

        let sync_settings = !matches!(&event, Event::TextDrop(drop) if !drop.is_insertion())
            && !matches!(
                event,
                Event::CursorMoved { .. }
                    | Event::FileDrop(_)
                    | Event::CursorLeft
                    | Event::MouseInput { .. }
                    | Event::MouseWheel { .. }
            );

        let update = self.root.handle_event(event);

        if let Some(action) = update.message {
            return self.handle_action(action);
        }

        self.apply_non_action_update(update.replace_message(None), sync_settings)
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

        self.apply_non_action_update(update.replace_message(None), true)
    }
}
