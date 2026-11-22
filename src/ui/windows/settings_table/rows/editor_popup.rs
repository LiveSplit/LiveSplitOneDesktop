//! Compact setting buttons and the forms they open. The setting binding owns
//! the values across openings. A form publishes edits to its own row, and
//! the embedding editor remains responsible for applying or discarding them.

use crate::ui::windows::settings_table::rows::setting_value_cell;
use livesplit_gui::{
    AccessibilityBuilder, FontContext, FrameRequest, GuiResult, PopupCommandProducer, PopupPanel,
    PopupSourceId, PopupStyles, PopupUpdate, PopupValue,
    accesskit::{ActionRequest, NodeId},
    graphics::{Canvas, Color, Rect},
    input::CursorIcon,
    theme::{Appearance, AppearanceHandle},
    widgets::{
        ActionButton, Button, ButtonData, ButtonProps, ButtonStyle, Column, Event, Insets, Measure,
        Padding, PanelReturn, Table, TableColumn, TableStyle, TextBlock, Update, Widget,
    },
};
use std::rc::Rc;

/// The two notifications supported by a settings form. Integer identifiers
/// belong only to this button's popup source.
pub const EDITED: usize = 0;
pub const BROWSE: usize = 1;

pub struct EditorButton<M, D> {
    button: ActionButton<D>,
    source: PopupSourceId,
    result: Box<dyn Fn(usize) -> Option<M>>,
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
        result: impl Fn(usize) -> Option<M> + 'static,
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
            button,
            source,
            result: Box::new(result),
        }
    }
}

impl<M, D: ButtonData + Clone + 'static> Widget<M> for EditorButton<M, D> {
    fn handle_event(&mut self, event: Event<'_>) -> Update<M> {
        if let Event::PopupResult(result) = &event
            && let Some(PopupValue::Custom(action)) = result.for_source(&self.source)
        {
            return Update {
                message: (self.result)(action),
                ..Update::redraw()
            };
        }
        let update = self.button.handle_event(event);
        Update::redraw_if(update.needs_redraw)
    }

    fn append_accessibility(
        &self,
        builder: &mut AccessibilityBuilder,
        path: &mut Vec<usize>,
        nodes: &mut Vec<NodeId>,
    ) {
        self.button.append_accessibility(builder, path, nodes)
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> Update<M> {
        Update::redraw_if(
            self.button
                .handle_accessibility_action(path, request)
                .needs_redraw,
        )
    }

    fn has_focus(&self) -> bool {
        self.button.has_focus()
    }

    fn clear_focus(&mut self) -> bool {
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
        self.button.frame_request()
    }

    fn measure(&mut self, fonts: &FontContext, width: f32) -> GuiResult<Measure> {
        self.button.measure(fonts, width)
    }

    fn layout(&mut self, fonts: &FontContext, rect: Rect) -> GuiResult<()> {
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
            setting_value_cell(TextBlock::new(label, appearance.body_text_style())),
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
