//! Compact setting buttons and the forms they open. The setting binding owns
//! the values across openings. A form publishes edits to its own row, and
//! the embedding editor remains responsible for applying or discarding them.

use crate::{
    localization::color_menu_labels,
    ui::{
        editor_controls::EditorControls,
        settings_table::{Lang, rows::setting_value_cell},
    },
};
use livesplit_gui::{
    AccessibilityBuilder, EditingContext, FontContext, FrameRequest, GuiResult,
    PopupCommandProducer, PopupPanel, PopupSourceId, PopupStyles, PopupUpdate, PopupValue,
    accesskit::{Action, ActionRequest, NodeId},
    graphics::{Canvas, Color, Rect},
    input::CursorIcon,
    theme::{Appearance, AppearanceHandle},
    widgets::{
        ActionButton, Button, ButtonData, ButtonProps, ButtonStyle, ColorButtonEdit,
        ColorButtonEditing, ColorValue, Column, Event, Insets, Measure, Padding, PanelReturn,
        Table, TableColumn, TableStyle, TextBlock, Update, Widget,
    },
};
use std::rc::Rc;

/// The two notifications supported by a settings form. Integer identifiers
/// belong only to this button's popup source.
pub const EDITED: usize = 0;
pub const BROWSE: usize = 1;

/// An optional setting has no copyable color until a paste or explicit edit
/// selects one. A multi-stop fill has no single-color editing target at all.
pub trait EditableSwatch {
    fn color(&self) -> Option<ColorValue>;
    fn replace(&self, color: ColorValue) -> bool;
}

struct SwatchEditing<D> {
    input: ColorButtonEditing,
    bounds: Rect,
    target: fn(&D) -> Option<&dyn EditableSwatch>,
}

impl<D> SwatchEditing<D> {
    fn apply<M>(
        edit: ColorButtonEdit,
        target: &dyn EditableSwatch,
        result: &dyn Fn(PopupValue) -> Option<M>,
    ) -> Update<M> {
        match edit {
            ColorButtonEdit::Paste(color) if target.replace(color) => Update {
                message: result(PopupValue::Custom(EDITED)),
                ..Update::redraw()
            },
            ColorButtonEdit::Menu(redraw) => Update::redraw_if(redraw),
            _ => Update::none(),
        }
    }
}

pub struct EditorButton<M, D> {
    swatch: Option<Box<SwatchEditing<D>>>,
    button: ActionButton<D>,
    source: PopupSourceId,
    result: Box<dyn Fn(PopupValue) -> Option<M>>,
}

impl<M, D: ButtonData + Clone + 'static> EditorButton<M, D> {
    /// One interactive button owns focus, accessibility and the anchored
    /// popup. Its painter reads the same live appearance for every kind of value.
    pub fn new<T: 'static>(
        value: D,
        appearance: &AppearanceHandle,
        popups: &PopupCommandProducer,
        return_to: Option<PanelReturn>,
        mut draw: impl FnMut(
            &D,
            &Canvas,
            &FontContext,
            Appearance,
            ButtonProps<'_>,
        ) -> GuiResult<Option<Rc<str>>>
        + 'static,
        build: impl Fn(Appearance) -> PopupPanel<T> + 'static,
        result: impl Fn(PopupValue) -> Option<M> + 'static,
    ) -> Self {
        let current = appearance.get();
        // Painted faces use only the button's sizing and focus geometry. Each
        // face paints with its actual dropdown or swatch style.
        let style = ButtonStyle {
            min_width: 0.0,
            min_height: current.dropdown_style().min_height,
            ..current.button_style()
        };
        let live = appearance.clone();
        let button = Button::with_style(value, style).with_painted_face(
            move |value, canvas, fonts, props| draw(value, canvas, fonts, live.get(), props),
        );
        // The label cell already shows the setting's description on hover.
        // Keep the action's accessible name without echoing it in a tooltip.
        let button = ActionButton::new(button, |_| "", current.tooltip_style(), popups);

        let source = PopupSourceId::new();
        let panel = appearance.clone();
        let button = button.with_panel_return(
            source.clone(),
            return_to,
            move |source, window, rect, popups| {
                build(panel.get()).open(source, window, rect, popups)
            },
        );
        Self {
            swatch: None,
            button,
            source,
            result: Box::new(result),
        }
    }
}

impl<M, D> EditorButton<M, D> {
    pub fn with_color_editing(
        mut self,
        controls: &EditorControls,
        lang: Lang,
        target: fn(&D) -> Option<&dyn EditableSwatch>,
    ) -> Self {
        self.swatch = Some(Box::new(SwatchEditing {
            input: ColorButtonEditing::new(
                controls.clipboard.clone(),
                color_menu_labels(lang),
                &controls.popups,
            ),
            bounds: Rect::default(),
            target,
        }));
        self
    }
}

impl<M, D: ButtonData + Clone + 'static> Widget<M> for EditorButton<M, D> {
    fn handle_event(&mut self, event: Event<'_>) -> Update<M> {
        if let Some(swatch) = &mut self.swatch {
            if let Some(target) = (swatch.target)(self.button.data()) {
                if let Some(edit) =
                    swatch
                        .input
                        .event(&event, self.button.has_focus(), swatch.bounds, || {
                            target.color()
                        })
                {
                    return SwatchEditing::<D>::apply(edit, target, &self.result);
                }
            } else {
                swatch.input.blur();
            }
        }
        if let Event::PopupResult(result) = &event
            && let Some(action) = result.for_source(&self.source)
        {
            return Update {
                message: (self.result)(action),
                ..Update::redraw()
            };
        }
        // The panel publishes its result separately. Opening it still owns Space.
        self.button.handle_event(event).replace_message(None)
    }

    fn append_accessibility(
        &self,
        builder: &mut AccessibilityBuilder,
        path: &mut Vec<usize>,
        nodes: &mut Vec<NodeId>,
    ) {
        if self
            .swatch
            .as_ref()
            .and_then(|s| (s.target)(self.button.data()))
            .is_some()
        {
            builder.with_primary_node(
                nodes,
                |builder, nodes| self.button.append_accessibility(builder, path, nodes),
                ColorButtonEditing::describe,
            );
        } else {
            self.button.append_accessibility(builder, path, nodes);
        }
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> Update<M> {
        if path.is_empty()
            && let Some(swatch) = &mut self.swatch
        {
            if request.action == Action::Blur {
                swatch.input.blur();
            }
            if let Some(target) = (swatch.target)(self.button.data())
                && let Some(edit) = swatch.input.accessibility(request, swatch.bounds)
            {
                return SwatchEditing::<D>::apply(edit, target, &self.result);
            }
        }
        Update::redraw_if(
            self.button
                .handle_accessibility_action(path, request)
                .needs_redraw,
        )
    }

    fn has_focus(&self) -> bool {
        self.button.has_focus()
    }

    fn editing(&self) -> Option<EditingContext> {
        let swatch = self.swatch.as_ref()?;
        let target = (swatch.target)(self.button.data())?;
        self.button
            .has_focus()
            .then(|| swatch.input.context(target.color().is_some()))
    }

    fn clear_focus(&mut self) -> bool {
        if let Some(swatch) = &mut self.swatch {
            swatch.input.blur();
        }
        self.button.clear_focus()
    }

    fn focus_first(&mut self) -> bool {
        self.button.focus_first()
    }

    fn focus_last(&mut self) -> bool {
        self.button.focus_last()
    }

    fn focused_rect(&self) -> Option<Rect> {
        self.button.focused_rect()
    }

    fn frame_request(&self) -> FrameRequest {
        self.button.frame_request().merge(
            self.swatch
                .as_ref()
                .map_or_else(FrameRequest::default, |s| s.input.frame_request()),
        )
    }

    fn measure(&mut self, fonts: &FontContext, width: f32) -> GuiResult<Measure> {
        self.button.measure(fonts, width)
    }

    fn layout(&mut self, fonts: &FontContext, rect: Rect) -> GuiResult<()> {
        if let Some(swatch) = &mut self.swatch {
            swatch.bounds = rect;
        }
        self.button.layout(fonts, rect)
    }

    fn draw(&mut self, canvas: &Canvas, fonts: &FontContext, caret: bool) -> GuiResult<()> {
        self.button.draw(canvas, fonts, caret)
    }

    fn cursor_icon(&self) -> CursorIcon {
        self.button.cursor_icon()
    }
}

/// Lay out all labels and editors in one grid. The label column can wrap
/// translations; selection text and slider thumbs never move the divider.
pub fn options<M: 'static, C: Widget<M> + 'static, const N: usize>(
    appearance: Appearance,
    rows: [(&str, C); N],
) -> Table<M> {
    // Logical points. At the preferred panel width, leave roughly two thirds
    // for a family name or a continuous drag. Each row has its own vertical gap.
    const LABEL_WIDTH: f32 = 128.0;
    const ROW_INSET: f32 = 3.0;
    let padding = Insets {
        top: ROW_INSET,
        bottom: ROW_INSET,
        ..Insets::default()
    };
    let mut grid = Table::with_style(TableStyle {
        odd_fill: Color::TRANSPARENT,
        even_fill: Color::TRANSPARENT,
        border: Color::TRANSPARENT,
        border_width: 0.0,
        left_cell_padding: Insets {
            right: 8.0,
            ..padding
        },
        right_cell_padding: padding,
        min_row_height: 0.0,
        constrained_column: TableColumn::Left(LABEL_WIDTH),
    });
    for (label, field) in rows {
        grid = grid.push_row(
            setting_value_cell(TextBlock::label(label, appearance.body_text_style())),
            setting_value_cell(field),
        );
    }
    grid
}

/// Reserve a readable field width independently of the parent table column.
/// The popup measures its actual height with the current fonts and language.
pub fn form(
    appearance: Appearance,
    content: impl FnOnce(&PopupStyles) -> Column<()>,
    mut changed: impl FnMut() -> bool + 'static,
) -> PopupPanel<()> {
    const WIDTH: f32 = 380.0;
    const INSET: f32 = 12.0;
    PopupPanel::with_styles(
        WIDTH,
        appearance.dropdown_style(),
        |styles| Padding::new(Insets::all(INSET), content(styles)),
        move |_| {
            if changed() {
                PopupUpdate::redraw_popup().with_result(PopupValue::Custom(EDITED))
            } else {
                PopupUpdate::none()
            }
        },
    )
}
