//! Settings controls, live preference previews and settings-window callbacks.
//!
//! Persistence and propagation to other windows belong to the application, which
//! supplies the live native theme and shared automatic-language input. Callers keep
//! the opening settings
//! snapshot and deliver resulting commands to preserve Apply/Cancel behavior.
//! The application publishes resolved appearance before existing refresh callbacks;
//! this window captures shell, section and row styles when rebuilding its root.

use crate::{
    appearance::ThemePreference,
    browser,
    hotkey::HotkeyDisplayResolver,
    localization::{self, AutomaticLanguage, Label, resolve},
    the_run::TheRunSettings,
    window_commands::SettingsWindowCommand,
    windows::{
        MessageDialogKind, SETTINGS_WINDOW_KEY, WindowContent, WindowWidget, main_window_icon,
        settings_table::{
            ImageRow, ImageSelectButtonHandle, SettingBinding, SettingsPanelAppearance,
            SettingsPanelMessages, SettingsUiContext, build_settings_panel, image_row,
            select_image,
        },
    },
};
use livesplit_core::{HotkeyConfig, Lang, settings::SettingsDescription};
use livesplit_gui::{
    AccessibilityBuilder, AccessibilityTreeState, EditingContext, FontContext, FrameRequest,
    GuiResult, NativeSwitches, NativeTextBodies, WindowDefinition, WindowTheme,
    accesskit::ActionRequest,
    diagnostics,
    dpi::LogicalSize,
    graphics::{Canvas, Rect},
    input::{CursorIcon, ModifiersState},
    theme::AppearanceHandle,
    widgets::{
        ButtonData, Column, DropdownHandle, Event, RenderState, Slot, SlotHandle, ToggleHandle,
        Update, Widget,
    },
};
use view::{
    GeneralPanelControls, build_general_panel, build_settings_sections, hotkey_permission_controls,
    settings_window_root, theme_dropdown_items, theme_dropdown_selected_index,
    theme_dropdown_value,
};
#[cfg(test)]
mod appearance_tests;
#[cfg(all(test, target_os = "windows"))]
mod desktop_tests;
#[cfg(test)]
mod tests;
mod the_run;
mod view;

/// The opening optional selection and the application's shared Automatic input.
/// Resolving labels must not erase the distinction used by Apply and Cancel.
pub struct SettingsWindowLanguageInputs {
    pub selected: Option<Lang>,
    pub automatic: AutomaticLanguage,
}

/// Saved selection and application-owned paint input have different lifetimes.
/// A resolved appearance cannot replace Automatic in preview/Apply state, and a
/// saved explicit selection cannot supply current paint during an unsaved preview.
pub struct SettingsWindowThemeInputs {
    pub selected: ThemePreference,
    pub appearance: AppearanceHandle,
}

pub struct SettingsWindow {
    popups: livesplit_gui::PopupCommandProducer,
    root: Column<SettingsWindowAction>,
    hotkeys: HotkeyConfig,
    hotkey_display_resolver: Option<HotkeyDisplayResolver>,
    hotkey_permission_help: Option<Label>,
    hotkey_permission_panel: SlotHandle<SettingsWindowAction>,
    original_language: Option<Lang>,
    preview_language: Option<Lang>,
    automatic_language: AutomaticLanguage,
    preview_theme: ThemePreference,
    general_language: DropdownHandle,
    general_theme: DropdownHandle,
    general_always_on_top: ToggleHandle,
    general_save_on_reset: ToggleHandle,
    general_speedrun_com: ToggleHandle,
    general_hardware_acceleration: ToggleHandle,
    the_run: the_run::Controls,
    startup_hardware_acceleration: bool,
    settings_panel: SlotHandle<SettingsWindowAction>,
    setting_bindings: Vec<SettingBinding>,
    modifiers: ModifiersState,
    // Root chrome captures this input at construction; custom hotkey buttons
    // retain a clone for live paint. Neither retains the app nor applies preferences.
    appearance: AppearanceHandle,
}

impl SettingsWindow {
    // These independently typed preferences/services preserve their distinct
    // saved/live lifetimes at the window's sole construction boundary.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        hotkeys: HotkeyConfig,
        language: SettingsWindowLanguageInputs,
        theme: SettingsWindowThemeInputs,
        always_on_top: bool,
        save_on_reset: bool,
        hardware_acceleration: bool,
        hotkey_display_resolver: Option<HotkeyDisplayResolver>,
        popups: &livesplit_gui::PopupCommandProducer,
    ) -> Self {
        // Automatic is a selection policy, not a translation-table key. Resolve
        // it once for this control tree while keeping the opening selection
        // for preview, Apply and Cancel.
        let selected_language = language.selected;
        let selected_theme = theme.selected;
        let lang = language.automatic.resolve(selected_language);

        let general_language = DropdownHandle::new(
            localization::dropdown_items_for(lang),
            localization::dropdown_selected_index(selected_language),
        );

        let general_theme = DropdownHandle::new(
            theme_dropdown_items(lang),
            Some(theme_dropdown_selected_index(selected_theme)),
        );

        let general_always_on_top = ToggleHandle::new(always_on_top);
        let general_save_on_reset = ToggleHandle::new(save_on_reset);
        let general_hardware_acceleration = ToggleHandle::new(hardware_acceleration);
        let settings_panel = SlotHandle::new(Column::new());
        let root = settings_window_root(lang, settings_panel.clone(), theme.appearance.get());

        let mut window = Self {
            popups: popups.clone(),
            root,
            hotkeys,
            hotkey_display_resolver,
            hotkey_permission_help: None,
            hotkey_permission_panel: SlotHandle::new(Column::new()),
            original_language: selected_language,
            preview_language: selected_language,
            automatic_language: language.automatic,
            preview_theme: selected_theme,
            general_language,
            general_theme,
            general_always_on_top,
            general_save_on_reset,
            general_speedrun_com: ToggleHandle::new(true),
            general_hardware_acceleration,
            the_run: the_run::Controls::new(
                TheRunSettings::default(),
                theme.appearance.clone(),
                popups,
            ),
            startup_hardware_acceleration: hardware_acceleration,
            settings_panel,
            setting_bindings: Vec::new(),
            modifiers: ModifiersState::default(),
            appearance: theme.appearance,
        };

        window.rebuild_root();
        window
    }

    pub fn with_startup_hardware_acceleration(mut self, enabled: bool) -> Self {
        // The saved preference can already differ from the renderer selected at
        // startup when Settings is reopened before a restart. Keep that baseline
        // independent of both the saved configuration and this dialog's toggle.
        self.startup_hardware_acceleration = enabled;
        self.rebuild_root();
        self
    }

    /// A newly available hook changes label resolution, not Settings values or
    /// recording. Retain existing row handles instead of rebuilding their drafts.
    pub fn set_hotkey_display_resolver(&mut self, resolver: Option<HotkeyDisplayResolver>) {
        self.hotkey_display_resolver = resolver.clone();

        for binding in &self.setting_bindings {
            binding.set_hotkey_display_resolver(resolver.clone());
        }
    }

    /// Update only the permission subpanel: a denied request must not replace
    /// text fields, lose an invalid hotkey draft or alter the opening snapshot.
    pub fn set_hotkey_permission_help(&mut self, help: Option<Label>) {
        self.hotkey_permission_help = help;
        self.hotkey_permission_panel
            .set_child(hotkey_permission_controls(
                self.effective_language(),
                help,
                self.appearance.get(),
            ));
    }

    /// Configure the opening permission guidance; None omits the entire action.
    pub fn with_hotkey_permission_help(mut self, help: Option<Label>) -> Self {
        self.set_hotkey_permission_help(help);
        self
    }

    pub fn with_speedrun_com(mut self, enabled: bool) -> Self {
        self.general_speedrun_com.set(enabled);
        self.rebuild_root();
        self
    }

    pub fn with_the_run_settings(mut self, settings: TheRunSettings) -> Self {
        self.the_run = the_run::Controls::new(settings, self.appearance.clone(), &self.popups);
        self.rebuild_root();
        self
    }

    /// Resolve display text without replacing the preview's Automatic selection.
    fn effective_language(&self) -> Lang {
        self.automatic_language.resolve(self.preview_language)
    }

    fn settings_description(&self) -> SettingsDescription {
        self.hotkeys.settings_description(self.effective_language())
    }

    fn rebuild_root(&mut self) {
        let lang = self.effective_language();
        let appearance = self.appearance.get();
        self.root = settings_window_root(lang, self.settings_panel.clone(), appearance);
        // The rebuilt root already invalidates both localized item lists.
        let _ = self
            .general_language
            .set_items(localization::dropdown_items_for(lang));
        let _ = self.general_theme.set_items(theme_dropdown_items(lang));
        let description = self.settings_description();

        let hotkeys_panel = build_settings_panel(
            &description,
            SettingsPanelMessages::new(
                SettingsWindowAction::ApplySettingsControls(lang),
                move |handle| SettingsWindowAction::ChooseImage { lang, handle },
            ),
            self.hotkey_display_resolver.clone(),
            lang,
            &SettingsUiContext::new(&self.popups),
            SettingsPanelAppearance::capture(&self.appearance),
        );

        self.setting_bindings = hotkeys_panel.bindings;
        self.set_hotkey_permission_help(self.hotkey_permission_help);
        let hotkeys_panel = Column::new()
            .push(hotkeys_panel.panel)
            .push(Slot::new(self.hotkey_permission_panel.clone()));

        let general_panel = build_general_panel(
            lang,
            GeneralPanelControls {
                language: self.general_language.clone(),
                theme: self.general_theme.clone(),
                always_on_top: self.general_always_on_top.clone(),
                save_on_reset: self.general_save_on_reset.clone(),
                speedrun_com: self.general_speedrun_com.clone(),
                hardware_acceleration: self.general_hardware_acceleration.clone(),
                startup_hardware_acceleration: self.startup_hardware_acceleration,
            },
            appearance,
            &self.popups,
        );

        self.settings_panel.set_child(build_settings_sections(
            lang,
            general_panel,
            hotkeys_panel,
            self.the_run.panel(lang),
            appearance,
            &self.popups,
        ));
    }

    fn sync_language_preview(&mut self) -> bool {
        let selected = localization::dropdown_lang(self.general_language.selected_index());

        // Lang no longer implements equality; its stable name identifies the choice,
        // while None must remain distinct from an explicit system language.
        if self.preview_language.map(|lang| lang.name()) == selected.map(|lang| lang.name()) {
            return false;
        }

        self.preview_language = selected;
        self.rebuild_root();
        true
    }

    fn sync_theme_preview(&mut self) -> Option<ThemePreference> {
        let selected = theme_dropdown_value(self.general_theme.selected_index());

        if self.preview_theme == selected {
            return None;
        }

        self.preview_theme = selected;
        Some(selected)
    }

    fn has_invalid_settings_input(&self) -> bool {
        let description = self.settings_description();
        self.setting_bindings
            .iter()
            .any(|binding| binding.has_invalid_input(&description))
    }

    fn sync_settings_from_controls(&mut self) -> Result<bool, SettingsSyncError> {
        let description = self.settings_description();
        let pending_change = self.setting_bindings.iter().find_map(|binding| {
            let next_value = binding.current_value(&description, None)?;
            (description.fields[binding.index()].value != next_value)
                .then_some((binding.index(), next_value))
        });

        let Some((index, value)) = pending_change else {
            return Ok(false);
        };

        match self.hotkeys.set_value(index, value) {
            Ok(()) => Ok(true),
            Err(()) => {
                self.rebuild_root();
                Err(SettingsSyncError::HotkeyAlreadyInUse)
            }
        }
    }

    /// Apply the settings rows' values, as after an image was selected in one.
    /// Select an image file's bytes in `row` of the settings shown now; see
    /// [`select_image`].
    pub fn select_image(&self, row: ImageRow, bytes: Vec<u8>) -> Option<bool> {
        select_image(&self.setting_bindings, row, bytes)
    }

    pub fn apply_settings_controls(&mut self) -> Update<SettingsWindowCommand> {
        self.apply_control_updates(false)
    }

    fn apply_control_updates(&mut self, needs_redraw: bool) -> Update<SettingsWindowCommand> {
        let language_changed = self.sync_language_preview();
        let preview_theme = self.sync_theme_preview();
        let changed = self.sync_settings_from_controls().unwrap_or(true);

        let preview_preferences = (language_changed || preview_theme.is_some()).then_some(
            SettingsWindowCommand::PreviewUiPreferences {
                lang: self.preview_language,
                theme: self.preview_theme,
            },
        );

        let message = preview_preferences;

        let integration_changed = self.the_run.sync_visibility(self.effective_language());
        let redraw = needs_redraw || changed || language_changed || integration_changed;

        Update {
            needs_redraw: redraw,
            message,
            scroll_request: None,
        }
    }

    fn event_can_change_controls(event: &Event<'_>) -> bool {
        matches!(
            event,
            Event::PopupResult(_)
                | Event::KeyboardInput(_)
                | Event::Edit { .. }
                | Event::Ime(_)
                | Event::MouseInput { .. }
                | Event::MouseWheel { .. }
                | Event::NativeSwitchActivated(_)
                | Event::NativeText(_)
        )
    }

    fn handle_action(&mut self, action: SettingsWindowAction) -> Update<SettingsWindowCommand> {
        match action {
            SettingsWindowAction::RequestHotkeyAccess(_) => {
                Update::redraw_with(SettingsWindowCommand::RequestHotkeyAccess)
            }
            // The row is named while the rows that showed the button exist.
            SettingsWindowAction::ChooseImage { handle, .. } => {
                match image_row(&self.setting_bindings, &handle) {
                    Some(row) => Update::with_message(SettingsWindowCommand::ChooseImage(row)),
                    None => {
                        diagnostics::report(format_args!(
                            "Ignored an image request from a settings row that no longer exists"
                        ));
                        Update::none()
                    }
                }
            }
            SettingsWindowAction::OpenTheRunSetup(_) => {
                match browser::open("https://therun.gg/livesplit") {
                    Ok(()) => Update::none(),
                    Err(_) => Update::redraw_with(SettingsWindowCommand::OpenMessageDialog {
                        title: resolve(Label::TheRunGgIntegration, self.effective_language())
                            .to_owned(),
                        description: resolve(Label::TheRunGgSetupFailed, self.effective_language())
                            .to_owned(),
                        kind: MessageDialogKind::Error,
                    }),
                }
            }
            SettingsWindowAction::ApplySettingsControls(_) => {
                match self.sync_settings_from_controls() {
                    Ok(changed) => Update::redraw_if(changed),
                    Err(SettingsSyncError::HotkeyAlreadyInUse) => Update::redraw(),
                }
            }
            SettingsWindowAction::ConfirmClose(_) => {
                if self.has_invalid_settings_input() {
                    return Update::redraw_with(SettingsWindowCommand::OpenMessageDialog {
                        title: resolve(Label::InvalidHotkeyTitle, self.effective_language())
                            .to_owned(),
                        description: resolve(
                            Label::InvalidHotkeyDescription,
                            self.effective_language(),
                        )
                        .to_owned(),
                        kind: MessageDialogKind::Error,
                    });
                }

                let changed = match self.sync_settings_from_controls() {
                    Ok(changed) => changed,
                    Err(SettingsSyncError::HotkeyAlreadyInUse) => {
                        return Update::redraw_with(SettingsWindowCommand::OpenMessageDialog {
                            title: resolve(Label::InvalidHotkeyTitle, self.effective_language())
                                .to_owned(),
                            description: resolve(
                                Label::HotkeyAlreadyInUseDescription,
                                self.effective_language(),
                            )
                            .to_owned(),
                            kind: MessageDialogKind::Error,
                        });
                    }
                };

                Update {
                    needs_redraw: changed,
                    message: Some(SettingsWindowCommand::ApplySettings {
                        hotkeys: self.hotkeys,
                        lang: localization::dropdown_lang(self.general_language.selected_index()),
                        theme: theme_dropdown_value(self.general_theme.selected_index()),
                        always_on_top: self.general_always_on_top.get(),
                        save_on_reset: self.general_save_on_reset.get(),
                        // Persist only on OK, just like the other general
                        // settings. The runner samples this only at startup;
                        // previewing a toggle must not replace live windows.
                        hardware_acceleration: self.general_hardware_acceleration.get(),
                        speedrun_com: self.general_speedrun_com.get(),
                        the_run: self.the_run.settings(),
                    }),
                    scroll_request: None,
                }
            }
            SettingsWindowAction::CancelClose(_) => {
                self.preview_language = self.original_language;
                Update::redraw_with(SettingsWindowCommand::Close)
            }
        }
    }
}

impl WindowContent for SettingsWindow {
    fn definition(&self, theme: Option<WindowTheme>) -> WindowDefinition {
        WindowDefinition::new(
            SETTINGS_WINDOW_KEY,
            resolve(Label::SettingsWindowTitle, self.effective_language()),
        )
        .icon(main_window_icon())
        .resizable(true)
        .surface_size(LogicalSize::new(520.0, 540.0))
        .min_surface_size(LogicalSize::new(360.0, 300.0))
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

impl livesplit_gui::WindowPresentation for SettingsWindow {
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
        self.rebuild_root();
    }
}

impl WindowWidget for SettingsWindow {
    type Command = SettingsWindowCommand;

    fn handle_event(&mut self, event: Event<'_>) -> Update<SettingsWindowCommand> {
        match &event {
            Event::ModifiersChanged(modifiers) => {
                self.modifiers = *modifiers;
            }

            Event::KeyboardInput(key_event)
                if self
                    .setting_bindings
                    .iter()
                    .any(SettingBinding::is_recording_hotkey) =>
            {
                let changed = self
                    .setting_bindings
                    .iter()
                    .any(|binding| binding.record_hotkey_input(key_event, self.modifiers));
                return Update::redraw_if(changed);
            }

            _ => {}
        }

        let event_can_change_controls = Self::event_can_change_controls(&event);
        let update = self.root.handle_event(event);

        if let Some(action) = update.message {
            return self.handle_action(action);
        }

        if event_can_change_controls {
            self.apply_control_updates(update.needs_redraw)
        } else {
            Update {
                needs_redraw: update.needs_redraw,
                message: None,
                scroll_request: update.scroll_request,
            }
        }
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> Update<SettingsWindowCommand> {
        let update = self.root.handle_accessibility_action(path, request);

        if let Some(action) = update.message {
            return self.handle_action(action);
        }

        self.apply_control_updates(update.needs_redraw)
    }
}

#[derive(Clone)]
enum SettingsWindowAction {
    RequestHotkeyAccess(Lang),
    ChooseImage {
        lang: Lang,
        handle: ImageSelectButtonHandle,
    },
    OpenTheRunSetup(Lang),
    ApplySettingsControls(Lang),
    ConfirmClose(Lang),
    CancelClose(Lang),
}

enum SettingsSyncError {
    HotkeyAlreadyInUse,
}

impl ButtonData for SettingsWindowAction {
    fn label(&self) -> &str {
        match self {
            Self::RequestHotkeyAccess(lang) => resolve(Label::EnableGlobalHotkeys, *lang),
            Self::ChooseImage { lang, .. } => resolve(Label::ChooseImage, *lang),
            Self::OpenTheRunSetup(lang) => resolve(Label::TheRunGgSetup, *lang),
            Self::ApplySettingsControls(lang) => resolve(Label::ApplySettingsControls, *lang),
            Self::ConfirmClose(lang) => resolve(Label::Ok, *lang),
            Self::CancelClose(lang) => resolve(Label::Cancel, *lang),
        }
    }
}
