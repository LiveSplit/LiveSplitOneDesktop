//! A fill palette, preview and controls for the active material. The row owns
//! colors and image drafts across openings. Commands edit those handles and
//! notify their owner; the native image chooser opens only after dismissal.

mod pages;
mod preview;

use crate::{
    localization::color_picker_labels,
    windows::{
        EditorControls,
        settings_table::{
            Appearance, AppearanceHandle, ColorPicker, ColorPickerHandle, Column, Label, Lang, Row,
            SettingsImage, TextBlock, TextBlockAlign, TextBlockStyle, VerticalAlign,
            gradient::{GradientControls, Mode},
            layout_background::LayoutBackgroundBinding,
            rows::{
                SettingRow,
                editor_popup::{self, EditorButton},
                fill_editor::{
                    pages::Pages,
                    preview::{DirectionCaption, Sample},
                },
                image_preview::{ImageDraft, ImagePreview},
            },
            tr,
        },
    },
};
use livesplit_gui::{
    PopupPanel, PopupStyles, PopupUpdate, PopupValue,
    icons::{ARROW_LEFT_RIGHT_ICON, ROTATE_CW_ICON},
    widgets::{
        ActionButton, Button, ButtonData, ButtonStyle, ColorPickerLabels, Flexible, Icon,
        IconDefinition, IconStyle, Insets, Padding, PercentageHandle, PercentageSlider, Widget,
    },
};
use std::rc::Rc;

// Logical points. Four translated palette choices fit on one row at this
// width, while a two-stop ramp remains legible in either direction.
const PANEL_WIDTH: f32 = 384.0;
const PANEL_INSET: f32 = 12.0;
const TILE_HEIGHT: f32 = 24.0;
const PREVIEW_HEIGHT: f32 = 68.0;
const CONTROL_GAP: f32 = 8.0;
const TILE_GAP: f32 = 5.0;

#[derive(Clone)]
pub struct FillEditor {
    colors: GradientControls,
    image: Option<ImageDraft>,
}

impl FillEditor {
    pub fn colors(colors: &GradientControls) -> Self {
        Self {
            colors: colors.clone(),
            image: None,
        }
    }

    pub fn background(control: &LayoutBackgroundBinding, saved: Option<SettingsImage>) -> Self {
        Self {
            colors: control.colors.clone(),
            image: Some(ImageDraft::new(
                control.image.clone(),
                control.percentages.clone(),
                saved,
            )),
        }
    }
}

#[derive(Clone)]
struct Swatch {
    name: Rc<str>,
    colors: GradientControls,
    lang: Lang,
}

impl ButtonData for Swatch {
    fn label(&self) -> &str {
        &self.name
    }

    fn accessibility_value(&self) -> Option<String> {
        Some(tr(self.colors.kind().label(), self.lang).to_owned())
    }
}

pub fn button<M: 'static>(
    row: SettingRow<'_>,
    live: &AppearanceHandle,
    editor: FillEditor,
    result: impl Fn(usize) -> Option<M> + 'static,
) -> impl Widget<M> + 'static {
    let appearance = row.appearance;
    let chrome = appearance.color_picker_style();
    let value = Swatch {
        name: row.label.into(),
        colors: editor.colors.clone(),
        lang: row.lang,
    };
    let inset = chrome.button_border_width;
    let button_style = |appearance: Appearance| {
        let chrome = appearance.color_picker_style();
        ButtonStyle {
            padding_x: chrome.button_border_width,
            padding_y: chrome.button_border_width,
            min_width: 0.0,
            min_height: chrome.button_height,
            border_radius: chrome.button_border_radius,
            ..appearance.button_style()
        }
    };
    let button = Button::with_style(value, button_style(live.get())).with_content(
        Sample::new(
            &editor,
            live.get(),
            chrome.button_height - 2.0 * inset,
            None,
        )
        .with_appearance(live),
    );
    let controls = row.controls.clone();
    let lang = row.lang;
    let style = live.clone();
    let action = ActionButton::new(
        button,
        ButtonData::label,
        appearance.tooltip_style(),
        &controls.popups,
    )
    .with_style_reader(move || button_style(style.get()));
    EditorButton::from_action(
        action,
        live,
        move |appearance| form(&editor, appearance, lang, &controls),
        result,
    )
}

#[derive(Clone, Copy)]
enum Action {
    Select(Mode),
    Direction,
    Swap,
    Browse,
}

#[derive(Clone)]
pub struct Command {
    action: Action,
    label: &'static str,
    colors: GradientControls,
    lang: Lang,
}

impl ButtonData for Command {
    fn label(&self) -> &str {
        self.label
    }

    fn toggled(&self) -> Option<bool> {
        match self.action {
            Action::Select(mode) => Some(mode == Mode::from_fill(self.colors.kind())),
            _ => None,
        }
    }

    fn accessibility_value(&self) -> Option<String> {
        matches!(self.action, Action::Direction)
            .then(|| tr(self.colors.kind().label(), self.lang).to_owned())
    }
}

struct Form<'a> {
    editor: &'a FillEditor,
    appearance: Appearance,
    lang: Lang,
    controls: &'a EditorControls,
    styles: &'a PopupStyles,
    picker_labels: Rc<ColorPickerLabels>,
}

impl Form<'_> {
    fn command(&self, action: Action, label: Label) -> Command {
        Command {
            action,
            label: tr(label, self.lang),
            colors: self.editor.colors.clone(),
            lang: self.lang,
        }
    }

    fn palette(&self) -> Row<Command> {
        let mut row = Row::new()
            .spacing(TILE_GAP)
            .vertical_align(VerticalAlign::Stretch);
        for &mode in self.editor.colors.family.modes() {
            let data = self.command(Action::Select(mode), mode.label());
            let label = TextBlock::new(
                data.label,
                TextBlockStyle {
                    wrap: true,
                    align: TextBlockAlign::Center,
                    ..self.appearance.body_text_style()
                },
            );
            let face = Column::new()
                .spacing(4.0)
                .push(Sample::new(
                    self.editor,
                    self.appearance,
                    TILE_HEIGHT,
                    Some(mode),
                ))
                .push(label);
            let style = ButtonStyle {
                padding_x: TILE_GAP,
                padding_y: TILE_GAP,
                min_width: 0.0,
                ..self.appearance.button_style()
            };
            row = row.push(
                Flexible::new(
                    Button::with_style(data, self.styles.button(style)).with_content(face),
                )
                .grow(1.0),
            );
        }
        row
    }

    fn color(&self, handle: &ColorPickerHandle, label: Label) -> ColorPicker {
        ColorPicker::new_with_style(
            handle.clone(),
            tr(label, self.lang),
            self.picker_labels.clone(),
            self.appearance.color_picker_style(),
            &self.controls.popups,
        )
        .with_text_clipboard(self.controls.clipboard.clone())
    }

    fn tool(&self, action: Action, label: Label, definition: &IconDefinition) -> Button<Command> {
        let cmd = self.command(action, label);
        let icon = Icon::from_definition(definition)
            .expect("the fill toolbar uses valid bundled Lucide icons")
            .with_style(IconStyle {
                size: 16.0,
                color: self.appearance.text_color(),
                ..Default::default()
            });
        let face = Row::new()
            .spacing(TILE_GAP)
            .vertical_align(VerticalAlign::Center)
            .push(icon);
        let face = if matches!(action, Action::Direction) {
            face.push(DirectionCaption::new(
                &cmd.colors,
                self.lang,
                self.appearance.body_text_style(),
            ))
        } else {
            face.push(TextBlock::new(cmd.label, self.appearance.body_text_style()))
        };
        Button::with_style(
            cmd,
            self.styles.button(self.appearance.dialog_button_style()),
        )
        .with_content(face)
    }

    fn image_page(&self) -> Column<Command> {
        let mut page = Column::new().spacing(CONTROL_GAP);
        let image = self
            .editor
            .image
            .as_ref()
            .expect("only a layout background offers image mode");
        if !image.handle.image_id().is_empty() {
            page = if image.available() {
                page.push(
                    Flexible::new(ImagePreview::new(image.clone(), self.appearance, self.lang))
                        .grow(1.0),
                )
            } else {
                page.push(TextBlock::new(
                    tr(Label::ImagePreviewUnavailable, self.lang),
                    self.appearance.body_text_style(),
                ))
            };
        }
        let label = if image.handle.image_id().is_empty() {
            Label::ChooseImage
        } else {
            Label::ChangeImage
        };
        let browse = Button::with_style(
            self.command(Action::Browse, label),
            self.styles.button(self.appearance.dialog_button_style()),
        )
        .wrap_label();
        let rows = [Label::Brightness, Label::Opacity, Label::Blur];
        page.push(browse).push(editor_popup::options(
            self.appearance,
            std::array::from_fn::<_, 3, _>(|i| {
                let label = tr(rows[i], self.lang);
                (
                    label,
                    PercentageSlider::new(
                        image.fields[i].clone(),
                        label,
                        tr(Label::PercentSuffix, self.lang),
                        self.styles.slider(self.appearance.slider_style()),
                    ),
                )
            }),
        ))
    }

    fn page(&self, mode: Mode) -> Column<Command> {
        let empty = || Column::new().spacing(CONTROL_GAP);
        // Extra room reserved for longer alternatives belongs to the preview.
        // In solid mode the entire preview is the actual color-picker button.
        let preview = || {
            empty().push(
                Flexible::new(Sample::new(
                    self.editor,
                    self.appearance,
                    PREVIEW_HEIGHT,
                    None,
                ))
                .grow(1.0),
            )
        };
        let colors = &self.editor.colors;
        match mode {
            Mode::Transparent => preview(),
            Mode::Plain => {
                empty().push(Flexible::new(self.color(&colors.primary, Label::FillColor)).grow(1.0))
            }
            Mode::Gradient | Mode::Alternating => {
                let stops = editor_popup::options(
                    self.appearance,
                    [
                        (
                            tr(Label::StartColor, self.lang),
                            self.color(&colors.primary, Label::StartColor),
                        ),
                        (
                            tr(Label::EndColor, self.lang),
                            self.color(&colors.secondary, Label::EndColor),
                        ),
                    ],
                );
                let mut tools = Row::new().spacing(CONTROL_GAP);
                if mode == Mode::Gradient {
                    tools =
                        tools.push(self.tool(Action::Direction, Label::Direction, &ROTATE_CW_ICON));
                }
                preview().push(stops).push(tools.push(self.tool(
                    Action::Swap,
                    Label::SwapColors,
                    &ARROW_LEFT_RIGHT_ICON,
                )))
            }
            Mode::Delta => {
                preview().push(self.tool(Action::Direction, Label::Direction, &ROTATE_CW_ICON))
            }
            Mode::Image => self.image_page(),
        }
    }
}

/// The native surface keeps its measured size while choosing a different fill.
/// A change to one stop or image slider publishes one update to the owning row.
pub fn form(
    editor: &FillEditor,
    appearance: Appearance,
    lang: Lang,
    controls: &EditorControls,
) -> PopupPanel<Command> {
    let model = editor.clone();
    let key = move || {
        (
            model.colors.key(),
            model
                .image
                .as_ref()
                .map(|i| i.fields.each_ref().map(PercentageHandle::fraction)),
        )
    };
    let mut previous = key();
    let colors = editor.colors.clone();
    let pages_colors = colors.clone();
    PopupPanel::with_styles(
        PANEL_WIDTH,
        appearance.dropdown_style(),
        |styles| {
            let form = Form {
                editor,
                appearance,
                lang,
                controls,
                styles,
                picker_labels: Rc::new(color_picker_labels(lang)),
            };
            let pages = editor
                .colors
                .family
                .modes()
                .iter()
                .map(|&m| (m, form.page(m)))
                .collect();
            Padding::new(
                Insets::all(PANEL_INSET),
                Column::new()
                    .spacing(10.0)
                    .push(form.palette())
                    .push(Pages::new(pages_colors, pages)),
            )
        },
        move |command: Option<Command>| {
            match command.map(|c| c.action) {
                Some(Action::Select(mode)) => {
                    colors.select_mode(mode);
                }
                Some(Action::Direction) => {
                    colors.select(colors.kind().next_direction());
                }
                Some(Action::Swap) => {
                    let a = colors.primary.get();
                    colors.primary.set(colors.secondary.get());
                    colors.secondary.set(a);
                }
                Some(Action::Browse) => {
                    // Release the popup before the native file chooser takes focus.
                    return PopupUpdate::close_with_owner_redraw()
                        .with_result(PopupValue::Custom(editor_popup::BROWSE));
                }
                None => {}
            }
            let next = key();
            if std::mem::replace(&mut previous, next) != next {
                PopupUpdate::redraw_popup().with_result(PopupValue::Custom(editor_popup::EDITED))
            } else {
                PopupUpdate::none()
            }
        },
    )
}
