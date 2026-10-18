//! Keep the credential controls separate from the general and hotkey panels.
//! Handles survive language/theme previews, and only OK applies these values
//! to the live client; editing or cancelling never starts an upload.

use std::cell::Cell;

use livesplit_core::Lang;
use livesplit_gui::{
    icons::EXTERNAL_LINK_ICON,
    text_input::{TextInput, TextInputStyle},
    theme::{FONT_SIZE_CONTROL, link_style, muted_text_color, text_color, text_input_style},
    widgets::{
        Align, Column, Flexible, HorizontalAlign, IconStyle, IconWidget, LinkWidget, Row, Table,
        TextInputChrome, TextInputHandle, TextInputWidget, ToggleHandle, ToggleWidget,
        TooltipWidget, VerticalAlign, WidgetSlot, WidgetSlotHandle,
    },
};

use super::{SettingsWindowAction, general_label_cell};
use crate::{
    localization::{Label, resolve},
    the_run::TheRunSettings,
};

fn upload_key_link(lang: Option<Lang>) -> TooltipWidget<SettingsWindowAction> {
    let mut style = link_style();
    style.padding_x = 4.0;
    style.padding_y = 4.0;
    // Match nearby icon actions; the glyph and tooltip identify navigation.
    style.colors.text = muted_text_color();
    style.colors.hover_text = text_color();
    let icon = IconWidget::from_definition(&EXTERNAL_LINK_ICON)
        .expect("external link icon definition should be valid")
        .with_style(IconStyle {
            // Match the hotkey delete icon's size and stroke weight.
            size: 20.0,
            stroke_width: 2.5,
            ..IconStyle::default()
        });
    TooltipWidget::new(
        LinkWidget::with_style(SettingsWindowAction::OpenTheRunSetup(lang), style).with_icon(icon),
        resolve(Label::TheRunGgSetup, lang),
    )
}

pub(super) struct Controls {
    pub key: TextInputHandle<KeyChrome>,
    pub live_tracking: ToggleHandle,
    pub stats_uploading: ToggleHandle,
    key_present: Cell<bool>,
    key_widget: WidgetSlotHandle<SettingsWindowAction>,
    table: WidgetSlotHandle<SettingsWindowAction>,
}

impl Controls {
    pub fn new(settings: TheRunSettings) -> Self {
        let key_present = Cell::new(!settings.upload_key.is_empty());
        let key = TextInputHandle::new(
            KeyChrome {
                label: String::new(),
                show_text: "",
                hide_text: "",
            },
            settings.upload_key,
            false,
        );
        key.with_field_mut(|field| field.input.set_secret(true));
        // Replacing the table must retain the actual input widget, not just
        // its value. Its controller owns focus/selection, so rebuilding it on
        // the first typed character would interrupt entry of the upload key.
        let key_widget = WidgetSlotHandle::new(TextInputWidget::new(key.clone()));
        Self {
            key,
            live_tracking: ToggleHandle::new(settings.live_tracking),
            stats_uploading: ToggleHandle::new(settings.stats_uploading),
            key_present,
            key_widget,
            table: WidgetSlotHandle::new(Table::new()),
        }
    }

    pub fn settings(&self) -> TheRunSettings {
        TheRunSettings {
            upload_key: self.key.text(),
            live_tracking: self.live_tracking.get(),
            stats_uploading: self.stats_uploading.get(),
        }
    }

    pub fn sync_visibility(&self, lang: Option<Lang>) -> bool {
        let present = !self.key.text().is_empty();
        if self.key_present.get() == present {
            return false;
        }
        self.key_present.set(present);
        self.table.set_child(self.build_table(lang));
        true
    }

    pub fn panel(&self, lang: Option<Lang>) -> Column<SettingsWindowAction> {
        self.key.with_field_mut(|field| {
            field.data.label = resolve(Label::TheRunGgUploadKey, lang).to_owned();
            field.data.show_text = resolve(Label::ShowText, lang);
            field.data.hide_text = resolve(Label::HideText, lang);
        });
        self.key_present.set(!self.key.text().is_empty());
        self.table.set_child(self.build_table(lang));
        Column::new()
            .spacing(0.0)
            .push(WidgetSlot::new(self.table.clone()))
    }

    fn build_table(&self, lang: Option<Lang>) -> Table<SettingsWindowAction> {
        let mut table = Table::new().push_row(
            general_label_cell(
                resolve(Label::TheRunGgUploadKey, lang),
                resolve(Label::TheRunGgUploadKeyDescription, lang),
            ),
            // Setup belongs next to key entry. Keep the website link outside
            // the input so it remains distinct from the eye inside the field.
            Align::new(
                Row::new()
                    .spacing(6.0)
                    .push(
                        Flexible::new(WidgetSlot::new(self.key_widget.clone()))
                            .grow(1.0)
                            .shrink(1.0)
                            .min_width(0.0),
                    )
                    .push(upload_key_link(lang)),
            )
            .horizontal(HorizontalAlign::Stretch)
            .vertical(VerticalAlign::Center),
        );
        // Hidden cells still leave the table's padding, row fill and minimum
        // height behind. Omit the whole rows until a key exists instead.
        if !self.key_present.get() {
            return table;
        }
        for (label, description, toggle) in [
            (
                Label::TheRunGgLiveTracking,
                Label::TheRunGgLiveTrackingDescription,
                self.live_tracking.clone(),
            ),
            (
                Label::TheRunGgStatsUploading,
                Label::TheRunGgStatsUploadingDescription,
                self.stats_uploading.clone(),
            ),
        ] {
            table = table.push_row(
                general_label_cell(resolve(label, lang), resolve(description, lang)),
                Align::new(
                    ToggleWidget::<SettingsWindowAction>::new("", toggle)
                        .with_accessibility_label(resolve(label, lang)),
                )
                .horizontal(HorizontalAlign::Center)
                .vertical(VerticalAlign::Center),
            );
        }
        table
    }
}

pub(super) struct KeyChrome {
    label: String,
    show_text: &'static str,
    hide_text: &'static str,
}

impl TextInputChrome for KeyChrome {
    fn label(&self) -> &str {
        ""
    }
    fn accessibility_label(&self) -> &str {
        &self.label
    }
    fn placeholder(&self) -> &str {
        ""
    }
    fn secret_visibility_label(&self, visible: bool) -> Option<&str> {
        Some(if visible {
            self.hide_text
        } else {
            self.show_text
        })
    }
    fn style(&self, _: &TextInput) -> TextInputStyle {
        text_input_style(FONT_SIZE_CONTROL)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use livesplit_gui::{FontContext, widgets::Widget};

    #[test]
    fn optional_rows_take_no_space_and_changes_preserve_key_focus() {
        let controls = Controls::new(TheRunSettings::default());
        let lang = Some(Lang::English);
        let fonts = FontContext::new(livesplit_gui::skia_safe::FontMgr::new());
        let mut panel = controls.panel(lang);
        let empty_height = panel.measure(&fonts, 520.0).unwrap().height;
        controls.key_widget.focus_first();
        controls
            .key
            .with_field_mut(|field| field.input.replace_selection("a"));
        assert!(controls.sync_visibility(lang));
        assert!(controls.key_widget.has_focus());
        assert!(panel.measure(&fonts, 520.0).unwrap().height > empty_height + 50.0);
        controls
            .key
            .with_field_mut(|field| field.input.set_text_and_reset_history(String::new()));
        assert!(controls.sync_visibility(lang));
        assert!(controls.key_widget.has_focus());
        assert_eq!(panel.measure(&fonts, 520.0).unwrap().height, empty_height);
    }
}
