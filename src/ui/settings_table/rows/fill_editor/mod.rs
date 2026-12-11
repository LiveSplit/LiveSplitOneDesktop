//! A fill palette, preview and controls for the active material. The row owns
//! colors and image drafts across openings. Commands edit those handles and
//! notify their owner; the native image chooser opens only after dismissal.

mod fields;
mod preview;
mod ramp;

use crate::{
    localization::{Label, color_picker_labels},
    ui::{
        editor_controls::{
            EditorControls, compact_action_icon_style, compact_action_style,
            file_target::FileTarget,
        },
        settings_table::{
            fills::{
                gradient::{Axis, Fill, GradientControls, Mode, QuarterTurn},
                layout_background::LayoutBackgroundBinding,
            },
            rows::{
                SettingRow,
                editor_popup::{self, EditableSwatch, EditorButton},
                fill_editor::{
                    fields::{Fields, Stop},
                    preview::Sample,
                    ramp::Ramp,
                },
                image_preview::{ImageDraft, ImagePreview},
                pages::Pages,
            },
            tr,
        },
    },
};
use livesplit_core::{Lang, settings::Image as SettingsImage};
use livesplit_gui::{
    ColorEditor, ColorEditorHandle, PopupPanel, PopupStyles, PopupUpdate, PopupValue,
    icons::{ARROW_UP_DOWN_ICON, ROTATE_CCW_ICON, ROTATE_CW_ICON},
    theme::{Appearance, AppearanceHandle},
    widgets::{
        ActionButton, Button, ButtonData, ColorValue, Column, Flexible, IconDefinition, Insets,
        Padding, PanelReturn, PercentageHandle, PercentageSlider, Row, SegmentedControl,
        SegmentedControlHandle, TextBlock, VerticalAlign, Widget,
    },
};
use std::{cell::Cell, path::Path, rc::Rc};

// Logical points. Four translated palette choices fit on one row at this
// width, while a two-stop ramp remains legible in either direction.
const PANEL_WIDTH: f32 = 384.0;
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
    fn pages(&self) -> Pages<Mode, Command> {
        let colors = self.colors.clone();
        Pages::new(move || Mode::from_fill(colors.kind()))
    }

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
        let (fill, first, second) = self.colors.key();
        let kind = tr(fill.label(), self.lang);
        Some(match fill {
            Fill::Plain => format!("{kind} {first}"),
            Fill::Gradient(_) | Fill::Alternating => {
                let start = tr(Label::StartColor, self.lang);
                let end = tr(Label::EndColor, self.lang);
                format!("{kind}, {start} {first}, {end} {second}")
            }
            // The timer supplies delta colors. Hidden draft stops do not
            // describe the active setting for any of these modes.
            Fill::Transparent | Fill::Delta(_) | Fill::Image => kind.to_owned(),
        })
    }
}

impl EditableSwatch for Swatch {
    fn color(&self) -> Option<ColorValue> {
        Some(self.colors.primary.get())
    }

    fn replace(&self, color: ColorValue) -> bool {
        self.colors.primary.set(color)
    }
}

pub fn button<M: 'static>(
    row: SettingRow<'_>,
    live: &AppearanceHandle,
    editor: FillEditor,
    return_to: Option<PanelReturn>,
    result: impl Fn(PopupValue) -> Option<M> + 'static,
) -> impl Widget<M> + 'static {
    let appearance = row.appearance;
    let value = Swatch {
        name: row.label.into(),
        colors: editor.colors.clone(),
        lang: row.lang,
    };
    let mut sample = Sample::new(
        &editor,
        appearance,
        appearance.color_picker_style().button_height,
    );
    let controls = row.controls.clone();
    let lang = row.lang;
    EditorButton::new(
        value,
        live,
        &row.controls.popups,
        return_to,
        move |_, canvas, fonts, appearance, props| {
            sample.draw_button(canvas, fonts, appearance, props)?;
            Ok(None)
        },
        move |appearance| form(&editor, appearance, lang, &controls),
        result,
    )
    .with_color_editing(row.controls, lang, |value| {
        (value.colors.kind() == Fill::Plain).then_some(value)
    })
}

#[derive(Clone)]
enum Action {
    Rotate(QuarterTurn),
    Swap,
    Browse,
    DropImage(Rc<Path>),
}

#[derive(Clone)]
pub struct Command {
    action: Action,
    label: &'static str,
}

impl ButtonData for Command {
    fn label(&self) -> &str {
        self.label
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
        }
    }

    fn tool(
        &self,
        action: Action,
        label: Label,
        icon: &'static IconDefinition,
    ) -> ActionButton<Command> {
        let appearance = self.appearance;
        let button = Button::with_style(
            self.command(action, label),
            compact_action_style(appearance, TOOL_SIZE),
        );
        ActionButton::new(
            button,
            ButtonData::label,
            appearance.tooltip_style().for_icon(),
            &self.controls.popups,
        )
        .with_icon(icon, move |state, enabled| {
            compact_action_icon_style(
                15.0,
                state.text_color(&appearance.button_style().colors, enabled),
            )
        })
        .expect("the gradient tools use valid bundled Lucide icons")
    }

    fn ramp(&self, mode: Mode, selected: &Rc<Cell<Stop>>) -> Column<Command> {
        let header = Row::new()
            .spacing(CONTROL_GAP)
            .vertical_align(VerticalAlign::Center);
        let header = match mode {
            Mode::Gradient | Mode::Alternating => {
                let tools = if mode == Mode::Gradient {
                    Column::new()
                        .push(self.tool(
                            Action::Rotate(QuarterTurn::Clockwise),
                            Label::RotateClockwise,
                            &ROTATE_CW_ICON,
                        ))
                        .push(self.tool(
                            Action::Rotate(QuarterTurn::Counterclockwise),
                            Label::RotateCounterclockwise,
                            &ROTATE_CCW_ICON,
                        ))
                } else {
                    Column::new().push(self.tool(
                        Action::Swap,
                        Label::SwapColors,
                        &ARROW_UP_DOWN_ICON,
                    ))
                };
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
            _ => header.push(
                Flexible::new(Sample::new(self.editor, self.appearance, PREVIEW_HEIGHT)).grow(1.0),
            ),
        };
        Column::new().push(header)
    }

    fn color_page(
        &self,
        selected: &Rc<Cell<Stop>>,
        editor: ColorEditorHandle,
        inset: f32,
    ) -> Column<Command> {
        let colors = &self.editor.colors;
        let mut headers = self
            .editor
            .pages()
            .push(&[Mode::Plain], self.ramp(Mode::Plain, selected))
            .push(&[Mode::Gradient], self.ramp(Mode::Gradient, selected));
        if colors.family.modes().contains(&Mode::Alternating) {
            headers = headers.push(&[Mode::Alternating], self.ramp(Mode::Alternating, selected));
        }
        // The shared picker draws both edge-to-edge dividers and inset
        // controls. Give it the full width and inset only the header above it.
        Column::new()
            .push(Padding::new(Insets::symmetric(inset, 0.0), headers))
            .push(ColorEditor::new(editor, self.appearance, self.styles))
    }

    fn image_page(&self) -> Column<Command> {
        let mut page = Column::new().spacing(CONTROL_GAP);
        let image = self
            .editor
            .image
            .as_ref()
            .expect("only a layout background offers image mode");
        let label = if image.handle.image_id().is_empty() {
            Label::ChooseImage
        } else {
            Label::ChangeImage
        };
        let caption = tr(label, self.lang);
        let on_drop = move |path: &Path| Command {
            action: Action::DropImage(path.into()),
            label: caption,
        };
        if !image.handle.image_id().is_empty() {
            page = if image.available() {
                let preview = ImagePreview::new(image.clone(), self.appearance, self.lang);
                page.push(Flexible::new(FileTarget::image(preview, on_drop)).grow(1.0))
            } else {
                let unavailable = TextBlock::new(
                    tr(Label::ImagePreviewUnavailable, self.lang),
                    self.appearance.body_text_style(),
                );
                page.push(FileTarget::image(unavailable, on_drop))
            };
        }
        let browse = Button::with_style(
            self.command(Action::Browse, label),
            self.styles.button(self.appearance.dialog_button_style()),
        )
        .wrap_label();
        let rows = [Label::Brightness, Label::Opacity, Label::Blur];
        page.push(FileTarget::image(browse, on_drop))
            .push(editor_popup::options(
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
    // Core derives both delta colors from the timer. Only these three styles
    // can be saved, so present them directly on that page.
    const DELTA_STYLES: [(Option<Axis>, Label); 3] = [
        (None, Label::DeltaPlain),
        (Some(Axis::Vertical), Label::DeltaVertical),
        (Some(Axis::Horizontal), Label::DeltaHorizontal),
    ];
    let delta_styles = modes.contains(&Mode::Delta).then(|| {
        SegmentedControlHandle::new(
            DELTA_STYLES.iter().map(|(_, label)| tr(*label, lang)),
            DELTA_STYLES
                .iter()
                .position(|(axis, _)| *axis == colors.delta_axis())
                .expect("all delta axes have a style"),
        )
    });
    let delta_handle = delta_styles.clone();
    let picker_style = appearance.color_picker_style();
    let inset = picker_style.popup_padding;
    let color_editor = ColorEditorHandle::new(
        colors.primary.get(),
        picker_style,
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
            // These pages contain ordinary widgets. Give each one the same
            // gutter as the picker, with the tab row providing the gap above.
            let content_insets = Insets {
                top: 0.0,
                ..Insets::all(inset)
            };
            let mut pages = editor
                .pages()
                .push(
                    &[Mode::Transparent],
                    Padding::new(
                        content_insets,
                        Sample::new(editor, appearance, PREVIEW_HEIGHT),
                    ),
                )
                .push(
                    &[Mode::Plain, Mode::Gradient, Mode::Alternating],
                    form.color_page(&markers, color_editor, inset),
                );
            if modes.contains(&Mode::Image) {
                pages = pages.push(
                    &[Mode::Image],
                    Padding::new(content_insets, form.image_page()),
                );
            }
            if let Some(handle) = &delta_handle {
                let controls = form.ramp(Mode::Delta, &markers).spacing(CONTROL_GAP).push(
                    SegmentedControl::new_with_style(
                        handle.clone(),
                        styles.segments(appearance.segmented_control_style()),
                    ),
                );
                pages = pages.push(&[Mode::Delta], Padding::new(content_insets, controls));
            }
            Column::new()
                .spacing(CONTROL_GAP)
                .push(Padding::new(
                    Insets {
                        bottom: 0.0,
                        ..Insets::all(inset)
                    },
                    SegmentedControl::new_with_style(
                        tabs,
                        styles.segments(appearance.segmented_control_style()),
                    ),
                ))
                .push(pages)
        },
        move |command: Option<Command>| {
            // Finish any edit in its original stop before routing the selected
            // tab or marker. Merely choosing a stop never dirties the layout.
            fields.apply();
            let mode = modes[picks.selected()];
            colors.select_mode(mode);
            if mode == Mode::Delta
                && let Some(styles) = &delta_styles
            {
                colors.select(Fill::Delta(DELTA_STYLES[styles.selected()].0));
            }
            if mode == Mode::Plain {
                selected.set(Stop::Start);
            }
            fields.select(selected.get());
            match command.map(|c| c.action) {
                Some(Action::Rotate(turn)) => {
                    if let Fill::Gradient(axis) = colors.kind() {
                        let (axis, reversed) = turn.apply(axis);
                        if reversed {
                            selected.set(fields.reverse_for_rotation());
                        }
                        colors.select(Fill::Gradient(axis));
                    }
                }
                Some(Action::Swap) => fields.swap(),
                Some(Action::DropImage(path)) => {
                    return PopupUpdate::close_with_owner_redraw()
                        .with_result(PopupValue::File(path));
                }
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
