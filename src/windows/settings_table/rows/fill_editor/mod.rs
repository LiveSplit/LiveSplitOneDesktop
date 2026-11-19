//! A fill palette, preview and controls for the active material. The row owns
//! colors and image drafts across openings. Commands edit those handles and
//! notify their owner; the native image chooser opens only after dismissal.

mod axis;
mod fields;
mod pages;
mod preview;
mod ramp;

use crate::{
    localization::color_picker_labels,
    windows::{
        EditorControls,
        editor_common::{compact_action_icon_style, compact_action_style},
        settings_table::{
            Appearance, AppearanceHandle, Column, Label, Lang, Row, SettingsImage, TextBlock,
            VerticalAlign,
            gradient::{GradientControls, Mode},
            layout_background::LayoutBackgroundBinding,
            rows::{
                SettingRow,
                editor_popup::{self, EditorButton},
                fill_editor::{
                    axis::AxisIcon,
                    fields::{Fields, Stop},
                    pages::Pages,
                    preview::Sample,
                    ramp::Ramp,
                },
                image_preview::{ImageDraft, ImagePreview},
            },
            tr,
        },
    },
};
use livesplit_gui::{
    ColorEditor, ColorEditorHandle, PopupPanel, PopupStyles, PopupUpdate, PopupValue,
    icons::ARROW_LEFT_RIGHT_ICON,
    widgets::{
        ActionButton, Button, ButtonData, ButtonStyle, Flexible, Insets, Padding, PanelReturn,
        PercentageHandle, PercentageSlider, SegmentedControl, SegmentedControlHandle, Widget,
    },
};
use std::{cell::Cell, rc::Rc};

// Logical points. Four translated palette choices fit on one row at this
// width, while a two-stop ramp remains legible in either direction.
const PANEL_WIDTH: f32 = 384.0;
const PANEL_INSET: f32 = 12.0;
const PREVIEW_HEIGHT: f32 = 52.0;
// The two stacked icon hit targets line up with the ramp edges.
const TOOL_SIZE: f32 = 26.0;
const CONTROL_GAP: f32 = 8.0;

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
    return_to: Option<PanelReturn>,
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
        Sample::new(&editor, live.get(), chrome.button_height - 2.0 * inset).with_appearance(live),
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
        return_to,
        move |appearance| form(&editor, appearance, lang, &controls),
        result,
    )
}

#[derive(Clone, Copy)]
enum Action {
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

impl Command {
    fn help(&self) -> &str {
        match self.action {
            Action::Direction => tr(self.colors.kind().label(), self.lang),
            _ => self.label,
        }
    }
}

impl ButtonData for Command {
    fn label(&self) -> &str {
        self.label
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

    fn icon_button(&self, button: Button<Command>) -> ActionButton<Command> {
        // These tools share the height of the ramp. Their accessible names also
        // appear on hover, leaving the gradient itself as the visual reference.
        ActionButton::new(
            button,
            Command::help,
            self.appearance.tooltip_style().for_icon(),
            &self.controls.popups,
        )
    }

    fn direction(&self) -> ActionButton<Command> {
        let button = Button::with_style(
            self.command(Action::Direction, Label::Direction),
            compact_action_style(self.appearance, TOOL_SIZE),
        )
        .with_content(AxisIcon::new(
            &self.editor.colors,
            compact_action_icon_style(15.0, self.appearance.text_color()),
        ));
        self.icon_button(button)
    }

    fn swap(&self) -> ActionButton<Command> {
        let appearance = self.appearance;
        let button = Button::with_style(
            self.command(Action::Swap, Label::SwapColors),
            compact_action_style(appearance, TOOL_SIZE),
        );
        self.icon_button(button)
            .with_icon(&ARROW_LEFT_RIGHT_ICON, move |state, enabled| {
                compact_action_icon_style(
                    15.0,
                    state.text_color(&appearance.button_style().colors, enabled),
                )
            })
            .expect("the swap action uses the bundled Lucide arrow-left-right")
    }

    fn ramp(&self, mode: Mode, selected: &Rc<Cell<Stop>>) -> Column<Command> {
        let header = Row::new()
            .spacing(CONTROL_GAP)
            .vertical_align(VerticalAlign::Center);
        let mut tools = Column::new();
        let header = match mode {
            Mode::Gradient | Mode::Alternating => {
                if mode == Mode::Gradient {
                    tools = tools.push(self.direction());
                }
                tools = tools.push(self.swap());
                header
                    .push(
                        Flexible::new(Ramp::new(
                            self.editor,
                            selected.clone(),
                            self.appearance,
                            self.lang,
                            PREVIEW_HEIGHT,
                        ))
                        .grow(1.0),
                    )
                    .push(tools)
            }
            Mode::Delta => header
                .push(
                    Flexible::new(Sample::new(self.editor, self.appearance, PREVIEW_HEIGHT))
                        .grow(1.0),
                )
                .push(self.direction()),
            _ => header.push(
                Flexible::new(Sample::new(self.editor, self.appearance, PREVIEW_HEIGHT)).grow(1.0),
            ),
        };
        Column::new().push(header)
    }

    fn color_page(&self, selected: &Rc<Cell<Stop>>, editor: ColorEditorHandle) -> Column<Command> {
        let colors = &self.editor.colors;
        let mut headers: Vec<(&'static [Mode], _)> = vec![
            (&[Mode::Plain], self.ramp(Mode::Plain, selected)),
            (&[Mode::Gradient], self.ramp(Mode::Gradient, selected)),
        ];
        if colors.family.modes().contains(&Mode::Alternating) {
            headers.push((&[Mode::Alternating], self.ramp(Mode::Alternating, selected)));
        }
        Column::new()
            .push(Pages::new(colors.clone(), headers))
            .push(ColorEditor::new(editor, self.appearance, self.styles))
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
}

/// The native surface keeps its measured size while choosing a different fill.
/// A change to one stop or image slider publishes one update to the owning row.
pub fn form(
    editor: &FillEditor,
    appearance: Appearance,
    lang: Lang,
    controls: &EditorControls,
) -> PopupPanel<Command> {
    let colors = editor.colors.clone();
    let modes = colors.family.modes();
    let initial = modes
        .iter()
        .position(|m| *m == Mode::from_fill(colors.kind()))
        .expect("the serialized mode belongs to this fill family");
    let tabs = SegmentedControlHandle::new(modes.iter().map(|m| tr(m.label(), lang)), initial);
    let picks = tabs.clone();
    let selected = Rc::new(Cell::new(Stop::Start));
    let markers = selected.clone();
    let color_editor = ColorEditorHandle::new(
        colors.primary.get(),
        appearance.color_picker_style(),
        Rc::new(color_picker_labels(lang)),
        controls.clipboard.clone(),
        &controls.popups,
    );
    let mut fields = Fields::new(&colors, color_editor.clone());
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
            };
            let mut pages: Vec<(&'static [Mode], _)> = vec![
                (
                    &[Mode::Transparent],
                    Column::new().push(
                        Flexible::new(Sample::new(editor, appearance, PREVIEW_HEIGHT)).grow(1.0),
                    ),
                ),
                (
                    &[Mode::Plain, Mode::Gradient, Mode::Alternating],
                    form.color_page(&markers, color_editor),
                ),
            ];
            if modes.contains(&Mode::Image) {
                pages.push((&[Mode::Image], form.image_page()));
            }
            if modes.contains(&Mode::Delta) {
                pages.push((&[Mode::Delta], form.ramp(Mode::Delta, &markers)));
            }
            Padding::new(
                Insets::all(PANEL_INSET),
                Column::new()
                    .spacing(CONTROL_GAP)
                    .push(SegmentedControl::new_with_style(
                        tabs,
                        styles.segments(appearance.segmented_control_style()),
                    ))
                    .push(Pages::new(editor.colors.clone(), pages)),
            )
        },
        move |command: Option<Command>| {
            // Finish any edit in its original stop before routing the selected
            // tab or marker. Merely choosing a stop never dirties the layout.
            fields.apply();
            let mode = modes[picks.selected()];
            colors.select_mode(mode);
            if mode == Mode::Plain {
                selected.set(Stop::Start);
            }
            fields.select(selected.get());
            match command.map(|c| c.action) {
                Some(Action::Direction) => colors.select(colors.kind().next_direction()),
                Some(Action::Swap) => fields.swap(),
                Some(Action::Browse) => {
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
