//! Text-input context-menu content, enabled actions, hit testing and painting,
//! for fields edited by the portable engine.
//!
//! The request captures the field's editing capabilities. Paint and accessibility
//! read live label snapshots. Row geometry includes decorative group dividers
//! so painting, hit testing and accessible bounds agree. Pointer coordinates
//! are popup-local logical units. The owning field executes the selected edit.

use crate::{
    AccessibilityBuilder, ClickSettings, FontContext, GuiResult, PopupValue,
    accessibility::rect_to_accesskit,
    accesskit::{Action, ActionRequest, Node, NodeId, Role},
    appearance::theme::{self, RowHighlight},
    graphics::{Canvas, Color, Point, Rect},
    host::window::anchor::PopupAnchor,
    interaction::{
        bindings::popup,
        events::{CursorIcon, ElementState, KeyEvent, MouseButton},
        list_navigation::{RowDirection, wrapping_matching_row},
    },
    popup::{
        PopupUpdate,
        content::{
            PopupAccessibilityInputs, PopupContent, PopupPaintInputs,
            menu_pointer::{MenuPointer, MenuTarget, PointerMenu},
        },
        drawing::{
            draw_menu_highlight, draw_menu_panel, draw_menu_separator, material::PopupSurface,
            menu_entry_text_color, menu_icon,
        },
    },
    text::editor::{
        TextInputContextMenuAction as EditAction, TextInputContextMenuLabels,
        TextInputContextMenuState,
    },
    widgets::{
        Icon, PopupMenuInitialSelection, build_ellipsized_line,
        overlays::{
            popup_menu::geometry::{LABEL_MARGIN, MENU_PADDING, SEPARATOR_HEIGHT, label_x},
            text_menu::TextInputContextMenuPopupRequest,
        },
    },
};
use dpi::{LogicalSize, PhysicalPosition};
use std::ops::Range;

/// As in the Edit menu, history, clipboard/selection edits and Select All
/// form separate groups. A gap occupies space but cannot receive an action.
const ROW_ACTIONS: [Option<EditAction>; 9] = [
    Some(EditAction::Undo),
    Some(EditAction::Redo),
    None,
    Some(EditAction::Cut),
    Some(EditAction::Copy),
    Some(EditAction::Paste),
    Some(EditAction::Delete),
    None,
    Some(EditAction::SelectAll),
];

/// Text fields use a 34-logical-pixel hit target for each command.
const ACTION_HEIGHT: f32 = 34.0;

struct Row {
    vertical: Range<f32>,
    // Retain the compiled paths with their command for the entire opening.
    // Repainting a highlight or changing language needs only the new ink.
    item: Option<(EditAction, Icon)>,
}

impl Row {
    fn rect(&self, width: f32) -> Rect {
        Rect::from_ltrb(0.0, self.vertical.start, width, self.vertical.end)
    }

    fn enabled_action(&self, state: TextInputContextMenuState) -> Option<EditAction> {
        let (action, _) = self.item.as_ref()?;
        state.allows(*action).then_some(*action)
    }
}

pub(crate) struct TextInputContextMenuPopup {
    pointer: MenuPointer<EditAction>,
    pub(crate) request: TextInputContextMenuPopupRequest,
    hovered_index: Option<usize>,
    rows: Vec<Row>,
    width: f64,
    font_size: f32,
}

impl PointerMenu for TextInputContextMenuPopup {
    type Command = EditAction;

    fn menu_pointer(&mut self) -> &mut MenuPointer<Self::Command> {
        &mut self.pointer
    }

    fn track_menu_pointer(&mut self, position: Point) -> PopupUpdate {
        self.handle_cursor_moved(position)
    }

    fn activate_menu_target(&mut self, target: MenuTarget<Self::Command>) -> PopupUpdate {
        target.activate(
            |action| {
                PopupUpdate::close_with_owner_redraw().with_result(PopupValue::TextInput(action))
            },
            |_| PopupUpdate::none(),
        )
    }
}

impl PopupContent for TextInputContextMenuPopup {
    fn panel_fill(&self, appearance: theme::Appearance) -> Color {
        appearance.panel_fill_color()
    }

    fn logical_size(&self) -> LogicalSize<f64> {
        LogicalSize::new(self.width.max(1.0), self.popup_height())
    }

    fn handle_cursor_moved(&mut self, position: Point, _window: &crate::Window) -> PopupUpdate {
        Self::handle_cursor_moved(self, position)
    }

    fn handle_cursor_left(&mut self) -> PopupUpdate {
        self.pointer.leave();
        PopupUpdate::none()
    }

    /// The field's editing actions as menu items, named as painted. The row
    /// keyboard and pointer select alike is the focus, since Enter acts on
    /// it; actions go through the same result as choosing the row.
    fn accessibility(
        &self,
        builder: &mut AccessibilityBuilder,
        inputs: PopupAccessibilityInputs<'_>,
    ) -> Vec<NodeId> {
        let labels = inputs.text_input_menu_labels.snapshot();
        let width = self.width as f32;
        let items = self
            .rows
            .iter()
            .enumerate()
            .filter_map(|(index, row)| {
                let (action, _) = row.item.as_ref()?;
                let mut node = Node::new(Role::MenuItem);
                node.set_label(labels.for_action(*action));
                node.set_bounds(rect_to_accesskit(row.rect(width)));

                if self.request.state.allows(*action) {
                    node.add_action(Action::Click);
                    node.add_action(Action::Focus);
                } else {
                    node.set_disabled();
                }

                let id = builder.push_node(&[index], node, Vec::new());

                if self.hovered_index == Some(index) {
                    builder.set_focus(id);
                }

                Some(id)
            })
            .collect();

        let mut menu = Node::new(Role::Menu);
        menu.set_bounds(rect_to_accesskit(Rect::from_wh(
            width,
            self.popup_height() as f32,
        )));
        let menu = builder.push_node(&[], menu, items);
        builder.set_focus(menu);
        vec![menu]
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> PopupUpdate {
        let Some(&index) = path.first() else {
            return PopupUpdate::none();
        };
        let Some(action) = self
            .rows
            .get(index)
            .and_then(|row| row.enabled_action(self.request.state))
        else {
            return PopupUpdate::none();
        };

        match request.action {
            Action::Click => {
                PopupUpdate::close_with_owner_redraw().with_result(PopupValue::TextInput(action))
            }
            Action::Focus => {
                let changed = self.hovered_index != Some(index);
                self.hovered_index = Some(index);
                PopupUpdate::from(changed)
            }
            _ => PopupUpdate::none(),
        }
    }

    fn handle_mouse_input(
        &mut self,
        state: ElementState,
        button: MouseButton,
        position: Option<Point>,
        _click_settings: ClickSettings,
        _source: Option<&dyn crate::TextDragSource>,
    ) -> PopupUpdate {
        self.menu_mouse_input(state, button, position)
    }

    fn handle_keyboard_input(&mut self, event: &KeyEvent) -> PopupUpdate {
        if event.state != ElementState::Pressed {
            return PopupUpdate::none();
        }

        let enabled = |row: &Row| row.enabled_action(self.request.state).is_some();

        let edge = |direction| match direction {
            RowDirection::Next => self.rows.iter().position(enabled),
            RowDirection::Previous => self.rows.iter().rposition(enabled),
        };

        let next = match popup::key_action(popup::Kind::Menu, event) {
            popup::KeyAction::Cancel => return PopupUpdate::close(),
            popup::KeyAction::Accept => {
                if let Some(action) = self
                    .hovered_index
                    .and_then(|index| self.rows[index].enabled_action(self.request.state))
                {
                    return PopupUpdate::close_with_owner_redraw()
                        .with_result(PopupValue::TextInput(action));
                }

                return PopupUpdate::none();
            }
            popup::KeyAction::First => edge(RowDirection::Next),
            popup::KeyAction::Last => edge(RowDirection::Previous),
            action @ (popup::KeyAction::Next | popup::KeyAction::Previous) => {
                let direction = if action == popup::KeyAction::Next {
                    RowDirection::Next
                } else {
                    RowDirection::Previous
                };

                self.hovered_index.map_or_else(
                    || edge(direction),
                    |index| wrapping_matching_row(&self.rows, index, direction, enabled),
                )
            }
            _ => return PopupUpdate::none(),
        };

        let changed = self.hovered_index != next;
        self.hovered_index = next;
        PopupUpdate::from(changed)
    }

    fn render(
        &mut self,
        canvas: &Canvas,
        fonts: &FontContext,
        width: f32,
        height: f32,
        _caret_visible: bool,
        paint: PopupPaintInputs<'_>,
    ) -> GuiResult<()> {
        let labels = paint.text_input_menu_labels.snapshot();
        Self::render(
            self,
            canvas,
            fonts,
            width,
            height,
            &labels,
            PopupSurface {
                chrome: paint.chrome,
                appearance: paint.appearance,
                material: paint.material,
            },
        )
    }

    fn cursor_icon(&self) -> CursorIcon {
        self.pointer.cursor_icon()
    }
}

impl TextInputContextMenuPopup {
    pub(crate) fn new(request: TextInputContextMenuPopupRequest) -> Self {
        let select_first = matches!(
            request.initial_selection,
            PopupMenuInitialSelection::FirstSelectable
        );

        // Compile the immutable icons once per opening. Resizing changes only
        // the cached row bounds, so keyboard selection and icon handles survive.
        let rows: Vec<_> = ROW_ACTIONS
            .into_iter()
            .map(|action| Row {
                vertical: 0.0..0.0,
                item: action.map(|action| (action, menu_icon::new(action.icon()))),
            })
            .collect();

        let hovered_index = if select_first {
            rows.iter()
                .position(|row| row.enabled_action(request.state).is_some())
        } else {
            None
        };
        let mut menu = Self {
            width: request.logical_width,
            font_size: theme::FONT_SIZE_BODY,
            pointer: MenuPointer::default(),
            request,
            hovered_index,
            rows,
        };
        menu.layout_rows(ACTION_HEIGHT);
        menu
    }

    pub(crate) fn placement(&self) -> (PopupAnchor, PhysicalPosition<i32>) {
        (
            PopupAnchor::Point(self.request.position),
            self.request.screen_position,
        )
    }

    fn layout_rows(&mut self, action_height: f32) {
        let mut top = MENU_PADDING;
        for row in &mut self.rows {
            let height = if row.item.is_some() {
                action_height
            } else {
                SEPARATOR_HEIGHT
            };
            row.vertical = top..top + height;
            top += height;
        }
    }

    pub(crate) fn size_for_owner(
        &mut self,
        appearance: theme::Appearance,
        available: Option<LogicalSize<f64>>,
    ) {
        let scale = appearance.text_scale();
        self.font_size = scale.apply(theme::FONT_SIZE_BODY);
        // Keep the icon gutter, separators and panel padding in logical units.
        // On short monitors share the remaining height among *all* actions.
        let inset = label_x(true) + LABEL_MARGIN;
        let label_width = (self.request.logical_width as f32 - inset).max(0.0);
        self.width =
            self.request.logical_width + f64::from(scale.control_extent(label_width) - label_width);
        let mut height =
            scale.control_extent(ACTION_HEIGHT - 2.0 * MENU_PADDING) + 2.0 * MENU_PADDING;
        if let Some(area) = available {
            self.width = self.width.min(area.width.max(1.0));
            let actions = EditAction::ALL.len();
            let separators = self.rows.len() - actions;
            let reserved = 2.0 * MENU_PADDING + separators as f32 * SEPARATOR_HEIGHT;
            height = height.min(((area.height as f32 - reserved) / actions as f32).max(1.0));
        }
        self.layout_rows(height);
    }

    pub(crate) fn popup_height(&self) -> f64 {
        f64::from(
            self.rows
                .last()
                .map_or(MENU_PADDING, |row| row.vertical.end)
                + MENU_PADDING,
        )
    }

    pub(crate) fn handle_cursor_moved(&mut self, position: Point) -> PopupUpdate {
        let hovered_index = self.hit_test(position);
        let target = MenuTarget::at(hovered_index, |index| {
            self.rows[index].enabled_action(self.request.state)
        });
        self.pointer.update(position, target);
        let changed = hovered_index != self.hovered_index;
        self.hovered_index = hovered_index;
        PopupUpdate::from(changed)
    }

    pub(crate) fn render(
        &mut self,
        canvas: &Canvas,
        fonts: &FontContext,
        width: f32,
        height: f32,
        labels: &TextInputContextMenuLabels,
        surface: PopupSurface,
    ) -> GuiResult<()> {
        let appearance = surface.appearance;
        let (_panel, backdrop) = draw_menu_panel(canvas, Rect::from_wh(width, height), surface);

        let text_x = label_x(true);
        for (index, row) in self.rows.iter_mut().enumerate() {
            let item_rect = row.rect(width);
            let Some((action, icon)) = &mut row.item else {
                draw_menu_separator(canvas, item_rect, backdrop.edge(appearance.border_color()));
                continue;
            };

            let enabled = self.request.state.allows(*action);
            let text_color = if self.hovered_index == Some(index) && enabled {
                draw_menu_highlight(canvas, item_rect, appearance, backdrop, RowHighlight::Hover)
            } else {
                menu_entry_text_color(appearance, backdrop, enabled, false)
            };

            menu_icon::draw(canvas, fonts, item_rect, icon, text_color)?;
            let paragraph = build_ellipsized_line(
                fonts,
                labels.for_action(*action),
                self.font_size,
                theme::FONT_FAMILIES,
                text_color,
                (width - text_x - LABEL_MARGIN).max(1.0),
            );

            let text_y = item_rect.top + ((item_rect.height() - paragraph.height()) * 0.5).max(0.0);
            paragraph.paint(canvas, Point::new(text_x, text_y));
        }

        Ok(())
    }

    fn hit_test(&self, point: Point) -> Option<usize> {
        self.rows
            .iter()
            .position(|row| row.rect(self.width as f32).contains(point))
    }
}

// Only this menu names actions with their labels, so the lookup stays with it
// and is not compiled where a native text editor shows the platform's menu.
impl TextInputContextMenuLabels {
    pub(crate) fn for_action(&self, action: EditAction) -> &str {
        match action {
            EditAction::Undo => &self.undo,
            EditAction::Redo => &self.redo,
            EditAction::Cut => &self.cut,
            EditAction::Copy => &self.copy,
            EditAction::Paste => &self.paste,
            EditAction::Delete => &self.delete,
            EditAction::SelectAll => &self.select_all,
        }
    }
}

#[cfg(test)]
mod tests;
