//! The optional-color swatch and its anchored chooser. The row keeps the custom
//! draft across openings. The popup publishes only changes to the active value.

use crate::{
    localization::color_picker_labels,
    windows::{
        EditorControls,
        settings_table::{
            Appearance, AppearanceHandle, Column, Label, Lang, SettingBinding, SettingsColor,
            optional_color::OptionalColorBinding,
            rows::{
                SettingRow, SettingRowWidgets,
                editor_popup::{self, EditorButton},
                pages::Pages,
                setting_value_cell,
            },
            tr,
        },
    },
};
use livesplit_gui::{
    ColorEditor, ColorEditorHandle, FontContext, GuiResult, PopupPanel, PopupUpdate, PopupValue,
    graphics::{
        Canvas, Rect,
        text::{LayoutFonts, Paragraph},
    },
    widgets::{
        ActionButton, Button, ButtonData, Event, Insets, Measure, Padding, SegmentedControl,
        Update, Widget, build_ellipsized_line, draw_color_swatch, format_hex,
    },
};
use std::{fmt::Write, rc::Rc};

#[derive(Clone)]
struct Value {
    name: Rc<str>,
    unset: &'static str,
    model: OptionalColorBinding,
}

impl ButtonData for Value {
    fn label(&self) -> &str {
        &self.name
    }

    fn accessibility_value(&self) -> Option<String> {
        Some(match self.model.selected() {
            None => self.unset.into(),
            Some(color) => {
                let mut hex = format_hex(color);
                if color.a < 1.0 {
                    write!(hex, "{:02X}", (color.a * 255.0).round() as u8)
                        .expect("writing into a String is infallible");
                }
                hex
            }
        })
    }
}

struct Face {
    value: Value,
    live: AppearanceHandle,
    rect: Rect,
    label: Option<LabelLayout>,
}

struct LabelLayout {
    fonts: LayoutFonts,
    width: f32,
    appearance: Appearance,
    line: Paragraph,
}

impl Widget<Value> for Face {
    fn measure(&mut self, _: &FontContext, width: f32) -> GuiResult<Measure> {
        let style = self.live.get().color_picker_style();
        Ok(Measure {
            width,
            height: style.button_height - 2.0 * style.button_border_width,
        })
    }

    fn layout(&mut self, _: &FontContext, rect: Rect) -> GuiResult<()> {
        self.rect = rect;
        Ok(())
    }

    fn handle_event(&mut self, _: Event<'_>) -> Update<Value> {
        Update::none()
    }

    fn draw(&mut self, canvas: &Canvas, fonts: &FontContext, _: bool) -> GuiResult<()> {
        let rect = self.rect;
        let appearance = self.live.get();
        if let Some(color) = self.value.model.selected() {
            let style = appearance.color_picker_style();
            let radius = (style.button_border_radius - style.button_border_width).max(0.0);
            draw_color_swatch(canvas, rect, radius, color, &style);
        } else {
            let style = appearance.button_style();
            let width = (rect.width() - 2.0 * style.padding_x).max(0.0);
            // A running layout can repaint the settings window without changing
            // the swatch. Shape its fallback label only when the inputs change.
            self.label.take_if(|layout| {
                layout.width != width
                    || layout.appearance != appearance
                    || !layout.fonts.matches(fonts)
            });
            let line = &self
                .label
                .get_or_insert_with(|| LabelLayout {
                    fonts: LayoutFonts::new(fonts),
                    width,
                    appearance,
                    line: build_ellipsized_line(
                        fonts,
                        self.value.unset,
                        style.font_size,
                        style.font_families,
                        style.colors.text,
                        width,
                    ),
                })
                .line;
            let save = canvas.save();
            canvas.clip_rect(rect, true);
            line.paint(
                canvas,
                (
                    rect.center_x() - line.longest_line() * 0.5,
                    rect.center_y() - line.height() * 0.5,
                ),
            );
            canvas.restore_to_count(save);
        }
        Ok(())
    }
}

pub fn row<M: Clone + 'static>(
    row: SettingRow<'_>,
    color: Option<SettingsColor>,
    live: &AppearanceHandle,
    apply: M,
) -> (SettingRowWidgets<M>, Option<SettingBinding>) {
    let model = OptionalColorBinding::new(color, row.lang);
    let value = Value {
        name: row.label.into(),
        unset: tr(Label::NotSpecified, row.lang),
        model: model.clone(),
    };
    let face = Face {
        value: value.clone(),
        live: live.clone(),
        rect: Rect::new_empty(),
        label: None,
    };
    let style = live.clone();
    let controls = row.controls.clone();
    let action = ActionButton::new(
        Button::with_style(value, editor_popup::swatch_style(live.get())).with_content(face),
        ButtonData::label,
        row.appearance.tooltip_style(),
        &controls.popups,
    )
    .with_style_reader(move || editor_popup::swatch_style(style.get()));
    let selection = model.clone();
    let lang = row.lang;
    let button = EditorButton::from_action(
        action,
        live,
        None,
        move |appearance| form(&selection, appearance, lang, &controls),
        move |result| (result == editor_popup::EDITED).then(|| apply.clone()),
    );
    (
        row.widgets(setting_value_cell(button)),
        Some(SettingBinding::OptionalColor {
            index: row.index,
            control: model,
        }),
    )
}

/// Draw the retained picker as a preview while the setting is unspecified.
/// The tabs remain operable, and this decorative page owns no input, native
/// text host or accessibility actions. Both pages have the same dimensions.
struct InactivePicker(ColorEditor);

impl Widget<()> for InactivePicker {
    fn handle_event(&mut self, _: Event<'_>) -> Update<()> {
        Update::none()
    }

    fn measure(&mut self, fonts: &FontContext, width: f32) -> GuiResult<Measure> {
        Widget::<()>::measure(&mut self.0, fonts, width)
    }

    fn layout(&mut self, fonts: &FontContext, rect: Rect) -> GuiResult<()> {
        Widget::<()>::layout(&mut self.0, fonts, rect)
    }

    fn draw(&mut self, canvas: &Canvas, fonts: &FontContext, _: bool) -> GuiResult<()> {
        // Composite the whole preview at 40% opacity so overlapping controls
        // and the checkerboard dim equally on opaque and glass surfaces.
        const INACTIVE_ALPHA: u8 = 102;
        let save = canvas.save_layer_alpha(None, INACTIVE_ALPHA);
        let result = Widget::<()>::draw(&mut self.0, canvas, fonts, false);
        canvas.restore_to_count(save);
        result
    }
}

pub fn form(
    model: &OptionalColorBinding,
    appearance: Appearance,
    lang: Lang,
    controls: &EditorControls,
) -> PopupPanel<()> {
    let style = appearance.color_picker_style();
    let width = style.popup_width;
    let inset = style.popup_padding;
    let picker = ColorEditorHandle::new(
        model.color.get(),
        style,
        Rc::new(color_picker_labels(lang)),
        controls.clipboard.clone(),
        &controls.popups,
    );
    let draft = picker.clone();
    let selection = model.clone();
    let mut previous = model.selected();
    PopupPanel::with_styles(
        width,
        appearance.dropdown_style(),
        |styles| {
            let selection = model.clone();
            let pages = Pages::new(move || selection.is_custom())
                .push(
                    &[false],
                    InactivePicker(ColorEditor::new(picker.clone(), appearance, styles)),
                )
                .push(&[true], ColorEditor::new(picker, appearance, styles));
            Column::new()
                .push(Padding::new(
                    Insets {
                        bottom: 0.0,
                        ..Insets::all(inset)
                    },
                    SegmentedControl::new_with_style(
                        model.mode.clone(),
                        styles.segments(appearance.segmented_control_style()),
                    ),
                ))
                .push(pages)
        },
        move |_| {
            // Keep the unquantized draft even when the same event clears the
            // override. Only the selected value can dirty the settings row.
            selection.color.set(draft.draft().color());
            let next = selection.selected();
            if std::mem::replace(&mut previous, next) != next {
                PopupUpdate::redraw_popup().with_result(PopupValue::Custom(editor_popup::EDITED))
            } else {
                PopupUpdate::none()
            }
        },
    )
}
