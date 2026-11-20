//! Modeless settings for the running auto splitter. The window owns only
//! widget state and overrides for one module instance. Run replacement and
//! module installation stay with the idle splits editor.

use crate::{
    localization::{Label, LanguageHandle, resolve},
    timer_command_sink::MainWindowCommandSink,
    window_commands::AutoSplitterWindowCommand,
    windows::{
        AUTO_SPLITTER_WINDOW_KEY, EditorControls, WindowContent, WindowWidget, main_window_icon,
        splits_editor_window::{
            AUTO_SPLITTER_SETTINGS_POLL_INTERVAL,
            auto_splitter::{AutoSplitterSettingsEditor, ModuleDraft, panel::SettingsButtons},
        },
    },
};
use livesplit_core::auto_splitting::Runtime;
use livesplit_gui::{
    AccessibilityBuilder, AccessibilityTreeState, EditingContext, FontContext, FrameRequest,
    GuiResult, NativeSwitches, NativeTextBodies, WindowDefinition, WindowPresentation, WindowTheme,
    accesskit::ActionRequest,
    dpi::LogicalSize,
    graphics::{Canvas, Rect},
    input::CursorIcon,
    theme::AppearanceHandle,
    widgets::{
        Align, Button, ButtonData, ButtonEnabledHandle, DialogScaffold, Event, HorizontalAlign,
        LabelHit, RenderState, Row, Slot, TextBlock, Update, Widget,
    },
};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Instant,
};

// Logical dimensions allow several settings to be seen beside the game. At
// the minimum size the panel scrolls and both footer buttons remain available.
const INITIAL_SIZE: LogicalSize<f64> = LogicalSize::new(520.0, 460.0);
const MIN_SIZE: LogicalSize<f64> = LogicalSize::new(320.0, 220.0);

#[derive(Clone)]
enum Action {
    Reset(LanguageHandle),
    File(String, LanguageHandle),
    Apply(LanguageHandle),
    Cancel(LanguageHandle),
}

impl SettingsButtons for Action {
    fn reset(language: &LanguageHandle) -> Self {
        Self::Reset(language.clone())
    }

    fn choose_file(key: String, language: &LanguageHandle) -> Self {
        Self::File(key, language.clone())
    }
}

impl ButtonData for Action {
    fn label(&self) -> &str {
        let (label, language) = match self {
            Self::Reset(lang) => (Label::ResetToDefaults, lang),
            Self::File(_, lang) => (Label::Open, lang),
            Self::Apply(lang) => (Label::Apply, lang),
            Self::Cancel(lang) => (Label::Cancel, lang),
        };
        resolve(label, language.get())
    }
}

/// Edits remain local until Apply, which keeps the window and runtime alive
/// for the next test. Dropping this window discards only outstanding edits.
pub struct AutoSplitterWindow {
    root: DialogScaffold<Action>,
    settings: AutoSplitterSettingsEditor<Action>,
    draft: ModuleDraft,
    apply_enabled: ButtonEnabledHandle,
    next_poll: Instant,
    focused: bool,
    language: LanguageHandle,
    appearance: AppearanceHandle,
    controls: EditorControls,
}

impl AutoSplitterWindow {
    pub fn new(
        runtime: Arc<Runtime<MainWindowCommandSink>>,
        path: PathBuf,
        language: LanguageHandle,
        appearance: AppearanceHandle,
        controls: EditorControls,
    ) -> Self {
        let settings = AutoSplitterSettingsEditor::new(Some(path));
        let apply_enabled = ButtonEnabledHandle::new(false);
        let root = Self::root(&settings, &language, &appearance, &apply_enabled);
        let mut window = Self {
            root,
            settings,
            draft: ModuleDraft::current(runtime),
            apply_enabled,
            next_poll: Instant::now(),
            focused: true,
            language,
            appearance,
            controls,
        };
        window.settings.sync(
            &mut window.draft,
            window.language.get(),
            window.appearance.get(),
        );
        window.refresh_panel();
        window
    }

    fn root(
        settings: &AutoSplitterSettingsEditor<Action>,
        language: &LanguageHandle,
        appearance: &AppearanceHandle,
        apply_enabled: &ButtonEnabledHandle,
    ) -> DialogScaffold<Action> {
        let appearance = appearance.get();
        let footer = Row::new()
            .spacing(12.0)
            .push(
                Button::with_style(
                    Action::Apply(language.clone()),
                    appearance.dialog_button_style(),
                )
                .with_enabled_handle(apply_enabled.clone()),
            )
            .push(Button::with_style(
                Action::Cancel(language.clone()),
                appearance.dialog_button_style(),
            ));
        DialogScaffold::new(
            Slot::new(settings.settings_panel.clone()),
            Align::new(footer).horizontal(HorizontalAlign::End),
            appearance.dialog_scroll_style(),
            appearance.dialog_footer_style(),
        )
    }

    fn refresh_panel(&self) {
        if self.settings.bindings.is_empty() {
            self.settings.settings_panel.set_child(TextBlock::new(
                resolve(Label::NoSettingsAvailable, self.language.get()),
                self.appearance.get().body_text_style(),
            ));
        } else {
            self.settings
                .refresh_panel(&self.language, self.appearance.get(), &self.controls);
        }
    }

    fn sync(&mut self) -> bool {
        let change =
            self.settings
                .sync(&mut self.draft, self.language.get(), self.appearance.get());
        if change.structure_changed {
            self.refresh_panel();
        }
        change.changed()
    }

    fn collect_edit(&mut self) -> bool {
        let Some((key, value)) = self.settings.pending_change() else {
            return false;
        };
        self.draft.set(&key, value);
        self.apply_enabled.set(true);
        self.sync();
        true
    }

    pub fn focused(&self) -> bool {
        self.focused
    }

    pub fn select_file(&mut self, key: &str, path: &Path) -> bool {
        self.settings.select_auto_splitter_setting_file(key, path) && self.collect_edit()
    }

    pub fn apply(&mut self, active: &Arc<Runtime<MainWindowCommandSink>>) -> bool {
        if !self.draft.applies_to(active) {
            return false;
        }
        self.collect_edit();
        self.draft.apply_current();
        self.apply_enabled.set(false);
        self.sync();
        true
    }

    fn update(
        &mut self,
        mut update: Update<Action>,
        input: bool,
    ) -> Update<AutoSplitterWindowCommand> {
        let changed = input && self.collect_edit();
        let message = match update.message.take() {
            Some(Action::Cancel(_)) => Some(AutoSplitterWindowCommand::Close),
            Some(Action::Apply(_)) => Some(AutoSplitterWindowCommand::Apply),
            Some(Action::File(key, _)) => self
                .settings
                .auto_splitter_setting_file_chooser(&key, self.language.get())
                .map(|chooser| AutoSplitterWindowCommand::ChooseFile(chooser, key)),
            Some(Action::Reset(_)) => {
                self.draft.reset();
                self.apply_enabled.set(true);
                self.sync();
                return Update::redraw();
            }
            None => None,
        };
        Update {
            needs_redraw: changed || update.needs_redraw,
            ..update.replace_message(message)
        }
    }
}

impl WindowContent for AutoSplitterWindow {
    fn definition(&self, theme: Option<WindowTheme>) -> WindowDefinition {
        // A normal resizable tool window keeps the timer available for testing.
        WindowDefinition::new(
            AUTO_SPLITTER_WINDOW_KEY,
            resolve(Label::AutoSplitter, self.language.get()),
        )
        .icon(main_window_icon())
        .resizable(true)
        .surface_size(INITIAL_SIZE)
        .min_surface_size(MIN_SIZE)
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

impl WindowPresentation for AutoSplitterWindow {
    fn frame_request(&self) -> FrameRequest {
        self.root
            .frame_request()
            .merge(FrameRequest::deadline(Some(self.next_poll)))
    }

    fn theme_changed(&mut self) {
        self.settings
            .refresh_chrome(self.language.get(), self.appearance.get());
        self.refresh_panel();
        self.root.replace_preserving_focus(Self::root(
            &self.settings,
            &self.language,
            &self.appearance,
            &self.apply_enabled,
        ));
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

    fn present_native_switches(&mut self, switches: NativeSwitches<'_>) {
        // Presentation only collects painted toggle tracks; toggles return no
        // update for it, and no settings synchronization may run per paint.
        let _ = self.root.handle_event(switches.event());
    }

    fn inspect_label(&mut self, hit: LabelHit<'_>) {
        let _ = self.root.handle_event(Event::InspectLabel(hit));
    }

    fn present_native_text(&mut self, bodies: NativeTextBodies<'_>) {
        // Presentation only collects painted text field bodies; fields return
        // no update for it, and no synchronization may run per paint.
        let _ = self.root.handle_event(bodies.event());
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
}

impl WindowWidget for AutoSplitterWindow {
    type Command = AutoSplitterWindowCommand;

    fn handle_event(&mut self, event: Event<'_>) -> Update<Self::Command> {
        if let Event::WindowFocused(focused) = event {
            let update = self.root.handle_event(event);
            self.focused = focused;
            let changed = self.collect_edit();
            return Update {
                needs_redraw: update.needs_redraw || changed,
                ..update.replace_message(Some(AutoSplitterWindowCommand::FocusChanged))
            };
        }

        let mut changed = false;
        if let Event::Frame { now, .. } = &event
            && *now >= self.next_poll
        {
            // An open/new splits document can unload this module at any time.
            // Never rebind unapplied edits to another run, even at the same path.
            if self.draft.widgets().is_none() {
                return Update::redraw_with(AutoSplitterWindowCommand::Close);
            }
            self.next_poll = *now + AUTO_SPLITTER_SETTINGS_POLL_INTERVAL;
            changed = self.sync();
        }
        let input = matches!(
            event,
            Event::MouseInput { .. }
                | Event::KeyboardInput(_)
                | Event::Edit { .. }
                | Event::Ime(_)
                | Event::PopupResult(_)
                | Event::NativeSwitchActivated(_)
                | Event::NativeText(_)
                | Event::Focused(_)
        );
        let mut update = self.root.handle_event(event);
        update.needs_redraw |= changed;
        self.update(update, input)
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> Update<Self::Command> {
        let update = self.root.handle_accessibility_action(path, request);
        self.update(update, true)
    }
}
