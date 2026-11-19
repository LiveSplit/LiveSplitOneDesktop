//! Compact setting buttons and the forms they open. The setting binding owns
//! the values across openings. A form publishes edits to its own row, and
//! the embedding editor remains responsible for applying or discarding them.

use crate::windows::{
    editor_common::compact_action_icon_style, settings_table::rows::setting_value_cell,
};
use livesplit_gui::{
    AccessibilityBuilder, FontContext, FrameRequest, GuiResult, PopupCommandProducer, PopupPanel,
    PopupSourceId, PopupStyles, PopupUpdate, PopupValue,
    accesskit::{ActionRequest, NodeId},
    graphics::{Canvas, Color, Rect},
    icons::SQUARE_PEN_ICON,
    input::CursorIcon,
    theme::{Appearance, AppearanceHandle, COMPACT_ICON_SIZE},
    widgets::{
        ActionButton, Button, ButtonData, Column, Event, Insets, Measure, Padding, Table,
        TableColumn, TableStyle, TextBlock, Update, Widget,
    },
};
use std::rc::Rc;

/// The two notifications supported by a settings form. Integer identifiers
/// belong only to this button's popup source.
pub const EDITED: usize = 0;
pub const BROWSE: usize = 1;

#[derive(Clone)]
pub struct Caption(pub &'static str);

impl ButtonData for Caption {
    fn label(&self) -> &str {
        self.0
    }
}

#[derive(Clone)]
pub struct FieldName(Rc<str>);

impl ButtonData for FieldName {
    fn label(&self) -> &str {
        &self.0
    }
}

pub struct EditorButton<M, D> {
    button: ActionButton<D>,
    source: PopupSourceId,
    result: Box<dyn Fn(usize) -> Option<M>>,
}

impl<M> EditorButton<M, FieldName> {
    pub fn new(
        label: &str,
        appearance: &AppearanceHandle,
        popups: &PopupCommandProducer,
        build: impl Fn(Appearance) -> PopupPanel<Caption> + 'static,
        result: impl Fn(usize) -> Option<M> + 'static,
    ) -> Self {
        let captured = appearance.get();
        let chrome = appearance.clone();
        let ink = appearance.clone();
        let button = ActionButton::new(
            Button::with_style(FieldName(label.into()), captured.icon_button_style()),
            ButtonData::label,
            captured.tooltip_style(),
            popups,
        )
        .with_style_reader(move || chrome.get().icon_button_style())
        .with_icon(&SQUARE_PEN_ICON, move |state, enabled| {
            let style = ink.get().icon_button_style();
            compact_action_icon_style(COMPACT_ICON_SIZE, state.text_color(&style.colors, enabled))
        })
        .expect("the shared edit icon has valid static geometry");
        Self::from_action(button, appearance, build, result)
    }
}

impl<M, D: ButtonData + Clone + 'static> EditorButton<M, D> {
    pub fn from_action(
        button: ActionButton<D>,
        appearance: &AppearanceHandle,
        build: impl Fn(Appearance) -> PopupPanel<Caption> + 'static,
        result: impl Fn(usize) -> Option<M> + 'static,
    ) -> Self {
        let source = PopupSourceId::new();
        let panel = appearance.clone();
        let button = button.with_popup(source.clone(), move |source, window, rect, popups| {
            build(panel.get()).open(source, window, rect, popups)
        });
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
pub fn options<C: Widget<Caption> + 'static, const N: usize>(
    appearance: Appearance,
    rows: [(&str, C); N],
) -> Table<Caption> {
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
    content: impl FnOnce(&PopupStyles) -> Column<Caption>,
    mut changed: impl FnMut() -> bool + 'static,
) -> PopupPanel<Caption> {
    const WIDTH: f32 = 380.0;
    const INSET: f32 = 12.0;
    PopupPanel::with_styles(
        WIDTH,
        appearance.dropdown_style(),
        |styles| Padding::new(Insets::all(INSET), content(styles)),
        move |button| {
            if button.is_some() {
                // File choosers have their own native focus loop. Release the
                // popup before its owner opens one. The retained row keeps edits.
                PopupUpdate::close_with_owner_redraw().with_result(PopupValue::Custom(BROWSE))
            } else if changed() {
                PopupUpdate::redraw_popup().with_result(PopupValue::Custom(EDITED))
            } else {
                PopupUpdate::none()
            }
        },
    )
}
