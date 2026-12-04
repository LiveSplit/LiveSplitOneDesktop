//! Owns the existing application preference state methods and live UI propagation.
//! Persistence decisions remain with command handling. UI-thread callers preserve
//! preview/apply/restore ordering and the startup hardware-acceleration snapshot
//! while publishing language, text locale and paint appearance before refreshing
//! live windows.
//! Native-window theme inputs are read directly from this application's state.

use crate::{
    app::{AppUiState, LiveSplitOne},
    localization::{self, get_locale_opt, text_input_context_menu_labels},
    storage::config::{Config, appearance::ThemePreference},
};
use livesplit_core::Lang;
use livesplit_gui::{
    WindowPresentation, WindowTheme,
    text_input::TextInputContextMenuLabelsHandle,
    theme::{CaretWidth, Contrast, LiveAppearance, Motion, TextScale},
};
use std::borrow::Cow;

impl AppUiState {
    /// Resolve Automatic without consulting another application's live selection.
    pub fn effective_language(&self) -> Lang {
        self.language.get()
    }

    /// The locale this instance's text is laid out for: the previewed UI
    /// language with the system locale's detail where it applies (see
    /// `AutomaticLanguage::text_locale`).
    pub fn text_locale(&self) -> Cow<'static, str> {
        self.automatic_language.text_locale(self.selected_language)
    }

    /// Resolve event-time application text from this instance's current preview.
    pub fn resolve(&self, label: localization::Label) -> &'static str {
        // Workflows can continue after a settings change. Read the live selection
        // for each prompt rather than retaining a language from workflow startup;
        // saved-language file/default operations keep their separate input.
        localization::resolve(label, self.effective_language())
    }

    pub fn from_config(
        config: &Config,
        automatic_language: localization::AutomaticLanguage,
    ) -> Self {
        let lang = automatic_language.resolve(config.selected_language());
        let selected_theme = config.selected_theme();
        Self {
            selected_language: config.selected_language(),
            language: localization::LiveLanguage::new(lang),
            automatic_language,
            selected_theme,
            system_theme: None,
            motion: Motion::Full,
            contrast: Contrast::Standard,
            caret_width: CaretWidth::DEFAULT,
            text_scale: TextScale::DEFAULT,
            startup_hardware_acceleration: config.hardware_acceleration(),
            saved_hardware_acceleration: config.hardware_acceleration(),
            text_input_menu_labels: TextInputContextMenuLabelsHandle::new(
                text_input_context_menu_labels(lang),
            ),
            appearance: LiveAppearance::new(selected_theme.resolve(None)),
        }
    }

    fn selected_theme(&self) -> ThemePreference {
        self.selected_theme
    }

    fn set_preferences(&mut self, lang: Option<Lang>, theme: ThemePreference) {
        let language_changed = get_locale_opt(self.selected_language) != get_locale_opt(lang);
        self.selected_language = lang;
        self.selected_theme = theme;

        // Keep every runtime reader on the same projection before publishing
        // appearance and invoking window refresh callbacks. Theme-only
        // changes need no new strings or immutable label allocation.
        if language_changed {
            self.language.set(self.automatic_language.resolve(lang));
            self.text_input_menu_labels
                .set(text_input_context_menu_labels(self.effective_language()));
        }

        self.publish_resolved_appearance();
    }

    fn publish_resolved_appearance(&mut self) {
        // The selection and recorded observation are the authority. Readers
        // receive only their projection, before any application refresh callback;
        // changing this cell neither schedules frames nor invokes consumer code.
        self.appearance.set(
            self.selected_theme
                .resolve(self.system_theme)
                .with_motion(self.motion)
                .with_contrast(self.contrast)
                .with_caret_width(self.caret_width)
                .with_text_scale(self.text_scale),
        );
    }

    fn restore_from_config(&mut self, config: &Config) {
        self.set_preferences(config.selected_language(), config.selected_theme());
    }

    fn sync_system_theme(&mut self, theme: Option<WindowTheme>) -> bool {
        if self.system_theme == theme {
            return false;
        }

        self.system_theme = theme;
        self.publish_resolved_appearance();
        true
    }
}

#[cfg(test)]
mod tests;

impl LiveSplitOne {
    /// Lay out text for the current UI language. Font fallback and the glyph
    /// forms of Han characters, shared by Chinese, Japanese and Korean, depend
    /// on it. Fonts arrive after startup composition, so this also runs when
    /// they become ready.
    pub fn sync_text_locale(&self) {
        if let Some(fonts) = &self.fonts {
            fonts.set_locale(&self.ui_state.text_locale());
        }
    }

    pub fn sync_text_scale(&mut self, scale: TextScale) {
        if self.ui_state.text_scale != scale {
            self.ui_state.text_scale = scale;
            self.ui_state.publish_resolved_appearance();
            self.sync_ui_appearance();
        }
    }

    pub fn sync_caret_width(&mut self, width: CaretWidth) {
        if self.ui_state.caret_width == width {
            return;
        }

        self.ui_state.caret_width = width;
        self.ui_state.publish_resolved_appearance();
        // Captured field styles use the same refresh path as other appearance
        // changes. Editing models/drafts survive, and new fields see this value.
        self.sync_ui_appearance();
    }

    pub fn sync_contrast(&mut self, contrast: Contrast) {
        if self.ui_state.contrast == contrast {
            return;
        }

        self.ui_state.contrast = contrast;
        self.ui_state.publish_resolved_appearance();
        // Only application chrome consumes this snapshot. The shared timer
        // layout and its authored colors are never rewritten by OS preferences.
        self.sync_ui_appearance();
    }

    pub fn sync_motion(&mut self, motion: Motion) {
        if self.ui_state.motion == motion {
            return;
        }

        self.ui_state.motion = motion;
        self.ui_state.publish_resolved_appearance();
        // Existing refreshes retain editing handles/drafts and build switches at
        // their actual value, so an in-flight transition settles immediately.
        // No renderer flag or timer frame demand is changed by this UI policy.
        self.sync_ui_appearance();
    }

    pub fn apply_ui_preferences(&mut self, lang: Option<Lang>, theme: ThemePreference) {
        self.ui_state.set_preferences(lang, theme);
        self.sync_ui_appearance();
    }

    pub fn restore_ui_preferences_from_config(&mut self) {
        self.config
            .read(|config| self.ui_state.restore_from_config(config));
        self.sync_ui_appearance();
    }

    pub fn preview_ui_preferences(&mut self, lang: Option<Lang>, theme: ThemePreference) {
        self.ui_state.set_preferences(lang, theme);
        self.sync_ui_appearance();
    }

    fn sync_ui_appearance(&mut self) {
        // Before the windows rebuild, so their new paragraphs are laid out for
        // the new language. An unchanged locale keeps every layout cache valid.
        self.sync_text_locale();

        if let Some(window) = self.main_window.as_mut() {
            window.theme_changed();
        }

        if let Some(window) = &mut self.auto_splitter_settings {
            window.theme_changed();
        }

        if let Some(window) = self.splits_editor.as_mut() {
            window.theme_changed();
        }

        if let Some(window) = self.layout_editor.as_mut() {
            window.theme_changed();
        }

        if let Some(window) = self.settings_window.as_mut() {
            window.theme_changed();
        }

        if let Some(window) = self.about_window.as_mut() {
            window.theme_changed();
        }

        for window in self.dialogs.values_mut() {
            window.theme_changed();
        }

        self.global_redraw_requested = true;
    }

    pub fn sync_system_theme(&mut self, theme: Option<WindowTheme>) {
        if !self.ui_state.sync_system_theme(theme) {
            return;
        }

        let selected_theme = self.ui_state.selected_theme();

        if selected_theme == ThemePreference::Automatic {
            self.sync_ui_appearance();
        }
    }
}
