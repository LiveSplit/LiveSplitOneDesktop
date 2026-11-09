//! Keep the credential controls separate from the general and hotkey panels.
//! Handles survive language/theme previews, and only OK applies these values
//! to the live client; editing or cancelling never starts an upload.
//! The initial empty table captures the caller's reader, as do table/link styles
//! at the existing panel and key-presence rebuilds. Key input chrome samples it at
//! existing live style observations without rebuilding the controller.

use crate::{
    localization::{Label, resolve},
    the_run::TheRunSettings,
    windows::{
        editor_common::{compact_action_icon_style, compact_action_link_style},
        settings_window::{SettingsWindowAction, view::general_label_cell},
    },
};
use livesplit_core::Lang;
use livesplit_gui::{
    icons::EXTERNAL_LINK_ICON,
    text_input::{TextInput as TextInputModel, TextInputStyle},
    theme::{Appearance, AppearanceHandle, COMPACT_ICON_SIZE, FONT_SIZE_CONTROL},
    widgets::{
        Align, Column, Flexible, HorizontalAlign, Icon, Link, Row, Slot, SlotHandle, Table,
        TextInput, TextInputChrome, TextInputHandle, Toggle, ToggleHandle, Tooltip, VerticalAlign,
    },
};
use std::cell::Cell;

fn upload_key_link(
    lang: Lang,
    appearance: Appearance,
    popups: &livesplit_gui::PopupCommandProducer,
) -> Tooltip<SettingsWindowAction> {
    let style = compact_action_link_style(appearance);
    let icon = Icon::from_definition(&EXTERNAL_LINK_ICON)
        .expect("external link icon definition should be valid")
        .with_style(compact_action_icon_style(
            COMPACT_ICON_SIZE,
            appearance.muted_text_color(),
        ));
    Tooltip::new_with_style(
        Link::with_style(SettingsWindowAction::OpenTheRunSetup(lang), style).with_icon(icon),
        resolve(Label::TheRunGgSetup, lang),
        appearance.tooltip_style().for_icon(),
        popups,
    )
}

pub struct Controls {
    pub key: TextInputHandle<KeyChrome>,
    pub live_tracking: ToggleHandle,
    pub stats_uploading: ToggleHandle,
    key_present: Cell<bool>,
    key_widget: SlotHandle<SettingsWindowAction>,
    table: SlotHandle<SettingsWindowAction>,
    // The reader neither retains Settings nor requests frames. Rebuilding the
    // table must preserve the actual key widget and its controller/focus state.
    appearance: AppearanceHandle,
    popups: livesplit_gui::PopupCommandProducer,
}

impl Controls {
    pub fn new(
        settings: TheRunSettings,
        appearance: AppearanceHandle,
        popups: &livesplit_gui::PopupCommandProducer,
    ) -> Self {
        let key_present = Cell::new(!settings.upload_key.is_empty());

        let key = TextInputHandle::new(
            KeyChrome {
                label: String::new(),
                show_text: "",
                hide_text: "",
                appearance: appearance.clone(),
            },
            settings.upload_key,
            false,
        );

        key.with_field_mut(|field| field.input.set_secret(true));

        // Replacing the table must retain the actual input widget, not just
        // its value. Its controller owns focus/selection, so rebuilding it on
        // the first typed character would interrupt entry of the upload key.
        let key_widget = SlotHandle::new(
            TextInput::new(key.clone(), popups)
                .with_secret_tooltip(appearance.get().tooltip_style()),
        );

        Self {
            key,
            live_tracking: ToggleHandle::new(settings.live_tracking),
            stats_uploading: ToggleHandle::new(settings.stats_uploading),
            key_present,
            key_widget,
            table: SlotHandle::new(Table::with_style(appearance.get().table_style())),
            appearance,
            popups: popups.clone(),
        }
    }

    pub fn settings(&self) -> TheRunSettings {
        TheRunSettings {
            upload_key: self.key.text(),
            live_tracking: self.live_tracking.get(),
            stats_uploading: self.stats_uploading.get(),
        }
    }

    pub fn sync_visibility(&self, lang: Lang) -> bool {
        let present = !self.key.text().is_empty();

        if self.key_present.get() == present {
            return false;
        }

        self.key_present.set(present);
        self.table
            .set_child(self.build_table(lang, self.appearance.get()));
        true
    }

    pub fn panel(&self, lang: Lang) -> Column<SettingsWindowAction> {
        self.key.with_field_mut(|field| {
            field.data.label = resolve(Label::TheRunGgUploadKey, lang).to_owned();
            field.data.show_text = resolve(Label::ShowText, lang);
            field.data.hide_text = resolve(Label::HideText, lang);
        });
        self.key_present.set(!self.key.text().is_empty());
        self.table
            .set_child(self.build_table(lang, self.appearance.get()));
        Column::new()
            .spacing(0.0)
            .push(Slot::new(self.table.clone()))
    }

    fn build_table(&self, lang: Lang, appearance: Appearance) -> Table<SettingsWindowAction> {
        let mut table = Table::with_style(appearance.table_style()).push_row(
            general_label_cell(
                resolve(Label::TheRunGgUploadKey, lang),
                resolve(Label::TheRunGgUploadKeyDescription, lang),
                appearance,
                &self.popups,
            ),
            // Setup belongs next to key entry. Keep the website link outside
            // the input so it remains distinct from the eye inside the field.
            Align::new(
                Row::new()
                    .spacing(6.0)
                    .push(
                        Flexible::new(Slot::new(self.key_widget.clone()))
                            .grow(1.0)
                            .shrink(1.0)
                            .min_width(0.0),
                    )
                    .push(upload_key_link(lang, appearance, &self.popups)),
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
                general_label_cell(
                    resolve(label, lang),
                    resolve(description, lang),
                    appearance,
                    &self.popups,
                ),
                Align::new(
                    Toggle::<SettingsWindowAction>::new_with_style(
                        "",
                        toggle,
                        appearance.toggle_style(),
                    )
                    .with_accessibility_label(resolve(label, lang)),
                )
                .horizontal(HorizontalAlign::Center)
                .vertical(VerticalAlign::Center),
            );
        }

        table
    }
}

pub struct KeyChrome {
    label: String,
    show_text: &'static str,
    hide_text: &'static str,
    // Styles stay live while the surrounding table retains its snapshot. This
    // reader outlives its publisher without retaining Settings or requesting frames.
    appearance: AppearanceHandle,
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

    fn style(&self, _: &TextInputModel) -> TextInputStyle {
        self.appearance.get().text_input_style(FONT_SIZE_CONTROL)
    }
}

#[cfg(test)]
mod tests {
    //! CPU key-controller, visibility and captured/live appearance coverage. Native
    //! windows, uploads and preference globals are outside these fixtures.
    use crate::windows::settings_window::the_run::*;
    use livesplit_gui::{
        FontContext, PopupCommandQueue, graphics::text::FontMgr, theme, widgets::Widget,
    };

    #[test]
    fn initial_empty_table_captures_owner_before_panel_population() {
        use crate::windows::settings_window::appearance_tests::paint;
        use livesplit_gui::theme::LiveAppearance;
        let fonts = FontContext::new(FontMgr::new());
        let mut owner = LiveAppearance::new(Appearance::Dark);
        let mut other = LiveAppearance::new(Appearance::Light);

        let controls = Controls::new(
            TheRunSettings::default(),
            owner.reader(),
            &PopupCommandQueue::new().producer(),
        );

        let independent = Controls::new(
            TheRunSettings::default(),
            other.reader(),
            &PopupCommandQueue::new().producer(),
        );

        // panel() replaces the slot. Observe the actual initial child first;
        // even an empty table paints its captured border when given a viewport.
        let mut initial = Slot::new(controls.table.clone());
        let mut other_initial = Slot::new(independent.table.clone());
        let (geometry, dark) = paint(&mut initial, &fonts);
        let (other_geometry, light) = paint(&mut other_initial, &fonts);
        assert_eq!(geometry.height, 0.0);

        assert_eq!(
            (geometry.width, geometry.height),
            (other_geometry.width, other_geometry.height)
        );

        assert!(
            dark != light,
            "the empty border distinguishes both palettes"
        );

        for (appearance, expected) in [(Appearance::Dark, &dark), (Appearance::Light, &light)] {
            let mut reference = Table::with_style(appearance.table_style());
            assert!(&paint(&mut reference, &fonts).1 == expected);
        }

        owner.set(Appearance::Light);
        other.set(Appearance::Dark);
        assert!(paint(&mut initial, &fonts).1 == dark);
        assert!(paint(&mut other_initial, &fonts).1 == light);

        let fresh = Controls::new(
            TheRunSettings::default(),
            owner.reader(),
            &PopupCommandQueue::new().producer(),
        );

        let mut fresh_slot = Slot::new(fresh.table.clone());
        assert!(paint(&mut fresh_slot, &fonts).1 == light);
        drop(owner);
        drop(other);
        assert!(paint(&mut initial, &fonts).1 == dark);
        assert!(paint(&mut other_initial, &fonts).1 == light);
        assert!(paint(&mut fresh_slot, &fonts).1 == light);
    }

    #[test]
    fn cached_table_rebuilds_follow_owner_without_replacing_key_selection_or_history() {
        use crate::windows::settings_window::appearance_tests::{
            assert_changed_only_within, assert_table_palette, input_bounds, paint,
        };
        use livesplit_gui::theme::LiveAppearance;
        let fonts = FontContext::new(FontMgr::new());
        let lang = Lang::German;
        let mut owner = LiveAppearance::new(Appearance::Dark);
        let mut other = LiveAppearance::new(Appearance::Light);

        let controls = Controls::new(
            TheRunSettings::default(),
            owner.reader(),
            &PopupCommandQueue::new().producer(),
        );

        let independent = Controls::new(
            TheRunSettings::default(),
            other.reader(),
            &PopupCommandQueue::new().producer(),
        );

        let mut panel = controls.panel(lang);
        let mut other_panel = independent.panel(lang);
        let (empty, dark) = paint(&mut panel, &fonts);
        let (_, light) = paint(&mut other_panel, &fonts);
        assert_table_palette(&dark, Appearance::Dark);
        assert_table_palette(&light, Appearance::Light);
        assert!(controls.key_widget.focus_first());
        controls.key.with_field_mut(|field| {
            field.input.replace_selection("é🔒中");
            // UTF-8 byte boundaries of the lock, independent of glyph metrics.
            field.input.set_selection(2, 6);
        });
        owner.set(Appearance::Light);
        assert!(controls.sync_visibility(lang));
        let (visible, captured) = paint(&mut panel, &fonts);
        assert!(visible.height > empty.height);
        assert_table_palette(&captured, Appearance::Light);
        assert!(controls.key_widget.has_focus());

        let assert_selection = || {
            controls.key.with_field_mut(|field| {
                assert_eq!(field.input.selected_text().as_deref(), Some("🔒"));
                assert_eq!(field.input.anchor(), 2);
                assert!(field.input.has_selection());
            })
        };

        assert_selection();
        owner.set(Appearance::Dark);
        assert!(!controls.sync_visibility(lang));
        // The table remains captured while only the existing key chrome is live.
        let current = paint(&mut panel, &fonts).1;
        assert_changed_only_within(&captured, &current, input_bounds(&panel));
        assert_table_palette(&current, Appearance::Light);
        let mut refreshed = controls.panel(lang);
        assert_table_palette(&paint(&mut refreshed, &fonts).1, Appearance::Dark);
        assert!(controls.key_widget.has_focus());
        assert_selection();
        // The model's undo history belongs to the portable editing engine; macOS
        // edits text natively (`livesplit_gui::text_input::NATIVE_EDITING`).
        #[cfg(not(target_os = "macos"))]
        {
            controls
                .key
                .with_field_mut(|field| assert!(field.input.undo()));
            assert!(controls.sync_visibility(lang));
            let (current, _) = paint(&mut panel, &fonts);
            assert_eq!((current.width, current.height), (empty.width, empty.height));
            assert!(controls.key_widget.has_focus());
            controls
                .key
                .with_field_mut(|field| assert!(field.input.redo()));
            assert!(controls.sync_visibility(lang));
            assert_eq!(controls.settings().upload_key, "é🔒中");
            assert!(controls.key_widget.has_focus());
        }
        let retained = paint(&mut panel, &fonts).1;
        drop(owner);
        other.set(Appearance::Dark);
        assert!(paint(&mut panel, &fonts).1 == retained);
        let current = paint(&mut other_panel, &fonts).1;
        assert_changed_only_within(&light, &current, input_bounds(&other_panel));
        assert_table_palette(&current, Appearance::Light);
    }

    fn assert_key_style(actual: &TextInputStyle, appearance: Appearance) {
        // Compare the full factory contract, not only the visible fill:
        // secret selection, focused/invalid colors and every layout field matter.
        let expected = appearance.text_input_style(FONT_SIZE_CONTROL);

        let metrics = |style: &TextInputStyle| {
            [
                style.label_font_size,
                style.text_font_size,
                style.padding_x,
                style.padding_y,
                style.border_radius,
                style.border_width,
                style.focused_border_width,
                style.line_height_factor,
                style.caret_width,
                style.single_line_layout_width,
                style.single_line_scroll_padding,
                style.trailing_text_gap,
            ]
        };

        let colors = |style: &TextInputStyle| {
            let colors = style.colors;
            [
                colors.fill,
                colors.border,
                colors.focused_border,
                colors.invalid_border,
                colors.label,
                colors.text,
                colors.invalid_text,
                colors.placeholder,
                colors.selection,
                colors.unfocused_selection,
                colors.preedit_text,
                colors.preedit_background,
            ]
        };

        assert_eq!(metrics(actual), metrics(&expected));
        assert_eq!(colors(actual), colors(&expected));
        assert_eq!(actual.font_families, expected.font_families);
        assert!(actual.single_line_text_align == expected.single_line_text_align);

        assert_eq!(
            actual.reserve_trailing_text_space,
            expected.reserve_trailing_text_space
        );

        assert_eq!(actual.invalid, expected.invalid);
    }

    #[test]
    fn retained_key_paints_live_owner_without_changing_secret_selection_or_history() {
        use crate::windows::settings_window::appearance_tests::paint;
        use livesplit_gui::theme::LiveAppearance;
        let fonts = FontContext::new(FontMgr::new());
        let lang = Lang::Japanese;

        let build = |appearance| {
            let controls = Controls::new(
                TheRunSettings::default(),
                appearance,
                &PopupCommandQueue::new().producer(),
            );

            // Use the real label initialization and actual retained controller;
            // this fixture paints only its key slot, without a native window.
            drop(controls.panel(lang));
            assert!(controls.key_widget.focus_first());
            controls.key.with_field_mut(|field| {
                field.input.replace_selection("é🔒中");
                field.input.set_selection(2, 6);
            });
            let widget = Slot::new(controls.key_widget.clone());
            (controls, widget)
        };

        let mut owner = LiveAppearance::new(Appearance::Dark);
        let other = LiveAppearance::new(Appearance::Dark);
        let (controls, mut widget) = build(owner.reader());
        let (independent, mut other_widget) = build(other.reader());
        let (geometry, independent_pixels) = paint(&mut other_widget, &fonts);

        for visible in [false, true] {
            controls
                .key
                .with_field_mut(|field| field.input.set_secret_visible(visible));

            for appearance in [
                Appearance::Dark,
                Appearance::Light,
                Appearance::Dark,
                Appearance::Light,
            ] {
                owner.set(appearance);
                controls.key.with_field_mut(|field| {
                    assert_key_style(&field.data.style(&field.input), appearance);

                    assert_eq!(
                        field.data.accessibility_label(),
                        resolve(Label::TheRunGgUploadKey, lang)
                    );

                    assert_eq!(
                        field.data.secret_visibility_label(visible),
                        Some(resolve(
                            if visible {
                                Label::HideText
                            } else {
                                Label::ShowText
                            },
                            lang
                        ))
                    );

                    assert!(field.input.is_secret());
                    assert_eq!(field.input.is_secret_visible(), visible);
                    assert_eq!(field.input.selected_text().as_deref(), Some("🔒"));
                    assert_eq!(field.input.anchor(), 2);
                });
                let (current, pixels) = paint(&mut widget, &fonts);

                assert_eq!(
                    (current.width, current.height),
                    (geometry.width, geometry.height)
                );

                let (fresh, mut fresh_widget) = build(LiveAppearance::new(appearance).reader());
                fresh
                    .key
                    .with_field_mut(|field| field.input.set_secret_visible(visible));
                assert!(pixels == paint(&mut fresh_widget, &fonts).1);
                assert!(paint(&mut other_widget, &fonts).1 == independent_pixels);
                assert!(controls.key_widget.has_focus());
                assert!(independent.key_widget.has_focus());
            }
        }

        let retained = paint(&mut widget, &fonts).1;
        drop(owner);
        assert!(paint(&mut widget, &fonts).1 == retained);
        controls.key.with_field_mut(|field| {
            // The model's undo history belongs to the portable editing engine; macOS
            // edits text natively (`livesplit_gui::text_input::NATIVE_EDITING`).
            #[cfg(not(target_os = "macos"))]
            {
                assert!(field.input.undo());
                assert!(field.input.text().is_empty());
                assert!(field.input.redo());
                assert_eq!(field.input.text(), "é🔒中");
            }
            assert!(field.input.is_secret());
            assert!(field.input.is_secret_visible());
        });
        assert!(controls.key_widget.has_focus());
    }

    #[test]
    fn optional_rows_take_no_space_and_changes_preserve_key_focus() {
        let controls = Controls::new(
            TheRunSettings::default(),
            theme::LiveAppearance::new(Appearance::Dark).reader(),
            &PopupCommandQueue::new().producer(),
        );

        let lang = Lang::English;
        let fonts = FontContext::new(FontMgr::new());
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
