//! The optional-color swatch and its anchored chooser. The row keeps the custom
//! draft across openings. The popup publishes only changes to the active value.

use crate::{
    localization::{Label, color_picker_labels},
    ui::{
        editor_controls::EditorControls,
        settings_table::{
            SettingControl,
            fills::optional_color::OptionalColorBinding,
            rows::{
                SettingRow, SettingRowWidgets,
                editor_popup::{self, EditableSwatch, EditorButton},
                pages::Pages,
                setting_value_cell,
            },
            tr,
        },
    },
};
use livesplit_core::{Lang, settings::Color as SettingsColor};
use livesplit_gui::{
    ColorEditor, ColorEditorHandle, FontContext, GuiResult, PopupPanel, PopupUpdate, PopupValue,
    graphics::{Canvas, Rect},
    theme::{Appearance, AppearanceHandle},
    widgets::{
        ButtonData, ButtonProps, ColorValue, Column, DropdownLabelCache, DropdownLayout, Event,
        Insets, Measure, Padding, SegmentedControl, Update, Widget, draw_color_button,
    },
};
use std::rc::Rc;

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
            Some(color) => color.to_string(),
        })
    }
}

impl EditableSwatch for Value {
    fn color(&self) -> Option<ColorValue> {
        self.model.selected()
    }

    fn replace(&self, color: ColorValue) -> bool {
        // Pasting into an unspecified setting explicitly selects its custom value.
        let changed = self.model.color.set(color);
        self.model.mode.set_selected(1) || changed
    }
}

struct Face {
    label: DropdownLabelCache,
}

impl Face {
    fn draw(
        &mut self,
        value: &Value,
        canvas: &Canvas,
        fonts: &FontContext,
        appearance: Appearance,
        props: ButtonProps<'_>,
    ) -> GuiResult<Option<Rc<str>>> {
        if let Some(color) = value.model.selected() {
            draw_color_button(
                canvas,
                props.rect,
                color,
                &appearance.color_picker_style(),
                props.state,
                props.focused,
            );
            return Ok(None);
        }

        let field = appearance.dropdown_style();
        let layout = DropdownLayout::new(props.rect, &field);
        let line = self
            .label
            .get(fonts, value.unset, &field, field.colors.text);
        Ok(layout.draw(
            canvas,
            &field,
            line,
            props.state,
            props.enabled,
            props.focused,
        ))
    }
}

pub fn row<M: Clone + 'static>(
    row: SettingRow<'_>,
    color: Option<SettingsColor>,
    live: &AppearanceHandle,
    apply: M,
) -> (SettingRowWidgets<M>, Option<SettingControl>) {
    let model = OptionalColorBinding::new(color, row.lang);
    let value = Value {
        name: row.label.into(),
        unset: tr(Label::NotSpecified, row.lang),
        model: model.clone(),
    };
    let mut face = Face {
        label: DropdownLabelCache::default(),
    };
    let controls = row.controls.clone();
    let selection = model.clone();
    let lang = row.lang;
    let button = EditorButton::new(
        value,
        live,
        &row.controls.popups,
        None,
        move |value, canvas, fonts, appearance, props| {
            face.draw(value, canvas, fonts, appearance, props)
        },
        move |appearance| form(&selection, appearance, lang, &controls),
        move |result| (result == PopupValue::Custom(editor_popup::EDITED)).then(|| apply.clone()),
    )
    .with_color_editing(row.controls, lang, |value| Some(value));
    (
        row.widgets(setting_value_cell(button)),
        Some(SettingControl::OptionalColor { control: model }),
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
