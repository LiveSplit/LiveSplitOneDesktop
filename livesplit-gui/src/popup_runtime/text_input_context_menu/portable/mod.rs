//! Text-input context-menu content, enabled actions, hit testing and painting,
//! for fields edited by the portable engine.
//!
//! The request supplies editor capabilities; actions are returned in input updates.
//! Paint callers supply
//! a current immutable label snapshot and resolved appearance. Neither depends
//! on process-current preferences. This module does not edit text or
//! manage native focus, and pointer positions must be popup-local logical units.

use crate::{
    AccessibilityBuilder, ClickSettings, FontContext, GuiResult, PopupValue,
    accessibility::rect_to_accesskit,
    accesskit::{Action, ActionRequest, Node, NodeId, Role},
    graphics::{Canvas, Color, Paint, Point, Rect},
    input::{CursorIcon, ElementState, KeyEvent, MouseButton},
    platform::{input::popup, windowing::PopupAnchor},
    popup_runtime::{
        PopupUpdate,
        content::{PopupAccessibilityInputs, PopupContent, PopupPaintInputs},
        drawing::{
            MENU_PANEL_RADIUS, build_paragraph, clip_to_popup_panel, draw_menu_highlight,
            draw_popup_border, draw_popup_panel_fill, draw_popup_shadow, menu_entry_text_color,
        },
        geometry::rect_contains,
        material::PopupSurface,
    },
    text_input::{
        TextInputContextMenuAction, TextInputContextMenuLabels, TextInputContextMenuState,
    },
    theme::{self, RowHighlight},
    widgets::{MenuAnchor, PopupMenuInitialSelection},
};
use dpi::{LogicalSize, PhysicalPosition};

/// Where and with which actions a field's context menu opens.
#[derive(Clone)]
pub(crate) struct TextInputContextMenuPopupRequest {
    pub state: TextInputContextMenuState,
    pub initial_selection: PopupMenuInitialSelection,
    pub anchor: PopupAnchor,
    pub screen_position: PhysicalPosition<i32>,
    pub logical_width: f64,
}

impl TextInputContextMenuPopupRequest {
    /// Standard editing-menu width in logical pixels, shared by standalone
    /// text fields and the color editor's channel fields.
    pub(crate) const WIDTH: f64 = 188.0;

    pub(crate) fn new(
        state: TextInputContextMenuState,
        target: MenuAnchor,
        owner_origin: PhysicalPosition<i32>,
        scale: f64,
    ) -> Self {
        // A keyboard invocation belongs to the focused field. A secondary
        // click belongs to its pointer position and starts without a selection.
        let initial_selection = match target {
            MenuAnchor::At(_) => PopupMenuInitialSelection::None,
            MenuAnchor::Below(_) => PopupMenuInitialSelection::FirstSelectable,
        };
        let anchor = PopupAnchor::from(target);
        Self {
            state,
            initial_selection,
            anchor,
            screen_position: anchor.screen_position(owner_origin, scale),
            logical_width: Self::WIDTH,
        }
    }
}

pub(crate) struct TextInputContextMenuPopup {
    pointer: popup::Pointer,
    pub(crate) request: TextInputContextMenuPopupRequest,
    hovered_index: Option<usize>,
    cursor_position: Point,
}

impl PopupContent for TextInputContextMenuPopup {
    fn panel_fill(&self, appearance: theme::Appearance) -> Color {
        appearance.panel_fill_color()
    }

    fn logical_size(&self) -> LogicalSize<f64> {
        LogicalSize::new(self.request.logical_width.max(1.0), self.popup_height())
    }

    fn handle_cursor_moved(&mut self, position: Point) -> PopupUpdate {
        Self::handle_cursor_moved(self, position)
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
        let width = self.request.logical_width as f32;
        let items = self
            .items()
            .iter()
            .enumerate()
            .map(|(index, item)| {
                let mut node = Node::new(Role::MenuItem);
                node.set_label(labels.for_action(item.action));
                node.set_bounds(rect_to_accesskit(self.item_rect(index, width)));

                if item.enabled {
                    node.add_action(Action::Click);
                    node.add_action(Action::Focus);
                } else {
                    node.set_disabled();
                }

                let id = builder.push_node(&[index], node, Vec::new());

                if self.hovered_index == Some(index) {
                    builder.set_focus(id);
                }

                id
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
        let Some((index, item)) = path
            .first()
            .and_then(|&index| Some((index, self.items().get(index)?.clone())))
            .filter(|(_, item)| item.enabled)
        else {
            return PopupUpdate::none();
        };

        match request.action {
            Action::Click => PopupUpdate::close_with_owner_redraw()
                .with_result(PopupValue::TextInput(item.action)),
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
        _click_settings: ClickSettings,
    ) -> PopupUpdate {
        Self::handle_mouse_input(self, state, button)
    }

    fn handle_keyboard_input(&mut self, event: &KeyEvent) -> PopupUpdate {
        if event.state != ElementState::Pressed {
            return PopupUpdate::none();
        }

        let items = self.items();
        use crate::list_navigation::{RowDirection, wrapping_matching_row};

        let edge = |direction| match direction {
            RowDirection::Next => items.iter().position(|item| item.enabled),
            RowDirection::Previous => items.iter().rposition(|item| item.enabled),
        };

        let next = match popup::key_action(popup::Kind::Menu, event) {
            popup::KeyAction::Cancel => return PopupUpdate::close(),
            popup::KeyAction::Accept => {
                if let Some(item) = self
                    .hovered_index
                    .and_then(|index| items.get(index))
                    .filter(|item| item.enabled)
                {
                    return PopupUpdate::close_with_owner_redraw()
                        .with_result(PopupValue::TextInput(item.action));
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
                    |index| wrapping_matching_row(&items, index, direction, |item| item.enabled),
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
                appearance: paint.appearance,
                material: paint.material,
            },
        )
    }

    fn cursor_icon(&self) -> CursorIcon {
        Self::cursor_icon(self)
    }
}

impl TextInputContextMenuPopup {
    pub(crate) fn new(request: TextInputContextMenuPopupRequest) -> Self {
        let select_first = matches!(
            request.initial_selection,
            PopupMenuInitialSelection::FirstSelectable
        );

        let mut popup = Self {
            pointer: popup::Pointer::default(),
            request,
            hovered_index: None,
            cursor_position: Point::new(0.0, 0.0),
        };

        if select_first {
            popup.hovered_index = popup.items().iter().position(|item| item.enabled);
        }

        popup
    }

    pub(crate) fn placement(&self) -> (PopupAnchor, PhysicalPosition<i32>) {
        (self.request.anchor, self.request.screen_position)
    }

    pub(crate) fn popup_height(&self) -> f64 {
        (self.items().len() as f64 * 34.0 + 12.0).max(1.0)
    }

    pub(crate) fn handle_cursor_moved(&mut self, position: Point) -> PopupUpdate {
        self.cursor_position = position;
        let hovered_index = self.hit_test(position);
        let changed = hovered_index != self.hovered_index;
        self.hovered_index = hovered_index;
        PopupUpdate::from(changed)
    }

    pub(crate) fn handle_mouse_input(
        &mut self,
        state: ElementState,
        button: MouseButton,
    ) -> PopupUpdate {
        match self.pointer.action(popup::Kind::Menu, state, button) {
            popup::PointerAction::None => return PopupUpdate::none(),
            popup::PointerAction::Cancel => return PopupUpdate::close(),
            popup::PointerAction::Track => return self.handle_cursor_moved(self.cursor_position),
            popup::PointerAction::Accept => {}
        }

        let Some(index) = self.hit_test(self.cursor_position) else {
            return PopupUpdate::close();
        };

        let items = self.items();
        let item = &items[index];

        if !item.enabled {
            return PopupUpdate::none();
        }

        PopupUpdate::close_with_owner_redraw().with_result(PopupValue::TextInput(item.action))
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
        let (appearance, material) = (surface.appearance, surface.material);
        canvas.clear(Color::TRANSPARENT);

        let panel_rect = Rect::from_xywh(0.0, 0.0, width, height);
        let _panel = clip_to_popup_panel(canvas, panel_rect, MENU_PANEL_RADIUS);
        let backdrop = surface.backdrop();

        draw_popup_shadow(
            canvas,
            Rect::from_xywh(
                panel_rect.left,
                panel_rect.top + 6.0,
                panel_rect.width(),
                panel_rect.height(),
            ),
            MENU_PANEL_RADIUS,
            Color::from_argb(36, 0, 0, 0),
            true,
            material,
        );

        let mut fill = Paint::default();
        fill.set_anti_alias(true);
        fill.set_color(appearance.panel_fill_color());
        draw_popup_panel_fill(canvas, panel_rect, MENU_PANEL_RADIUS, &fill, backdrop);

        draw_popup_border(
            canvas,
            panel_rect,
            MENU_PANEL_RADIUS,
            1.0,
            appearance.border_color(),
            true,
            backdrop,
        );

        for (index, item) in self.items().iter().enumerate() {
            let item_rect = self.item_rect(index, width);

            let text_color = if self.hovered_index == Some(index) && item.enabled {
                draw_menu_highlight(canvas, item_rect, appearance, backdrop, RowHighlight::Hover)
            } else {
                menu_entry_text_color(appearance, backdrop, item.enabled, false)
            };

            let paragraph = build_paragraph(
                fonts,
                labels.for_action(item.action),
                14.0,
                theme::FONT_FAMILIES,
                text_color,
                (width - 28.0).max(1.0),
            );

            let text_y = item_rect.top + ((item_rect.height() - paragraph.height()) * 0.5).max(0.0);
            paragraph.paint(canvas, Point::new(14.0, text_y));
        }

        Ok(())
    }

    pub(crate) fn cursor_icon(&self) -> CursorIcon {
        CursorIcon::Pointer
    }

    fn items(&self) -> [TextInputContextMenuItem; 5] {
        [
            TextInputContextMenuItem {
                action: TextInputContextMenuAction::Cut,
                enabled: self.request.state.can_cut,
            },
            TextInputContextMenuItem {
                action: TextInputContextMenuAction::Copy,
                enabled: self.request.state.can_copy,
            },
            TextInputContextMenuItem {
                action: TextInputContextMenuAction::Paste,
                enabled: self.request.state.can_paste,
            },
            TextInputContextMenuItem {
                action: TextInputContextMenuAction::Delete,
                enabled: self.request.state.can_delete,
            },
            TextInputContextMenuItem {
                action: TextInputContextMenuAction::SelectAll,
                enabled: self.request.state.can_select_all,
            },
        ]
    }

    fn item_rect(&self, index: usize, width: f32) -> Rect {
        Rect::from_xywh(0.0, 6.0 + index as f32 * 34.0, width, 34.0)
    }

    fn hit_test(&self, point: Point) -> Option<usize> {
        self.items().iter().enumerate().find_map(|(index, _)| {
            rect_contains(
                self.item_rect(index, self.request.logical_width as f32),
                point,
            )
            .then_some(index)
        })
    }
}

// Only this menu names actions with their labels, so the lookup stays with it
// and is not compiled where a native text editor shows the platform's menu.
impl TextInputContextMenuLabels {
    pub(crate) fn for_action(&self, action: TextInputContextMenuAction) -> &str {
        match action {
            TextInputContextMenuAction::Cut => &self.cut,
            TextInputContextMenuAction::Copy => &self.copy,
            TextInputContextMenuAction::Paste => &self.paste,
            TextInputContextMenuAction::Delete => &self.delete,
            TextInputContextMenuAction::SelectAll => &self.select_all,
        }
    }
}

#[derive(Clone)]
struct TextInputContextMenuItem {
    action: TextInputContextMenuAction,
    enabled: bool,
}

#[cfg(test)]
mod tests;
