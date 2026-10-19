//! Menu state, input handling and row/control geometry.
//!
//! Child popup requests and placement live in children; painting lives in render.
//! The runner owns native hierarchy teardown and deferred focus resolution. Pointer
//! positions are popup-local logical units; stored screen positions are physical.

mod children;
mod render;

use crate::FontContext;
use skia_safe::{Point, Rect};
use winit::{
    cursor::CursorIcon,
    dpi::PhysicalPosition,
    event::{ElementState, KeyEvent, MouseButton},
    keyboard::{Key, NamedKey},
    window::{Window, WindowId},
};

use super::{
    PopupCommandProducer, PopupSourceId, PopupUpdate,
    content::{PopupContent, PopupPaintInputs},
    geometry::rect_contains,
};
use crate::{
    theme::AppearanceHandle,
    widgets::{PopupMenuButton, PopupMenuEntry, PopupMenuPopupRequest},
};

pub(super) struct MenuPopup {
    pub(super) request: PopupMenuPopupRequest,
    hovered_index: Option<usize>,
    active_index: Option<usize>,
    cursor_position: Point,
    pub(super) open_submenu_index: Option<usize>,
    pub(super) child_source_id: Option<PopupSourceId>,
    pub(super) tooltip_source_id: Option<PopupSourceId>,
    pub(super) open_tooltip_target: Option<MenuTooltipTarget>,
    window_id: Option<WindowId>,
    screen_position: PhysicalPosition<i32>,
    monitor_bounds: Option<ScreenBounds>,
    scale_factor: f64,
    // Descendant tooltips measure with this menu's runtime, without acquiring
    // fonts from an unrelated loop. None explicitly disables tooltip measurement.
    fonts: Option<FontContext>,
    // Tooltip requests snapshot this owner's appearance when they are built.
    // The runtime supplies the same owner to the separate menu paint boundary.
    appearance: AppearanceHandle,
    // Descendants stay attached to the queue that opened this menu. The weak
    // producer cannot retain queued content or prolong the consumer's lifetime.
    producer: PopupCommandProducer,
}

impl PopupContent for MenuPopup {
    fn logical_size(&self) -> winit::dpi::LogicalSize<f64> {
        winit::dpi::LogicalSize::new(self.request.logical_width.max(1.0), self.popup_height())
    }

    fn handle_focused(&mut self, focused: bool) -> PopupUpdate {
        Self::handle_focused(self, focused)
    }

    fn handle_cursor_moved(&mut self, position: Point) -> PopupUpdate {
        Self::handle_cursor_moved(self, position)
    }

    fn handle_mouse_input(&mut self, state: ElementState, button: MouseButton) -> PopupUpdate {
        Self::handle_mouse_input(self, state, button)
    }

    fn handle_keyboard_input(&mut self, event: &KeyEvent) -> PopupUpdate {
        Self::handle_keyboard_input(self, event)
    }

    fn render(
        &mut self,
        canvas: &skia_safe::Canvas,
        fonts: &FontContext,
        width: f32,
        height: f32,
        _caret_visible: bool,
        paint: PopupPaintInputs<'_>,
    ) -> crate::GuiResult<()> {
        Self::render(self, canvas, fonts, width, height, paint.appearance)
    }

    fn cursor_icon(&self) -> CursorIcon {
        Self::cursor_icon(self)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MenuToggleSide {
    Left,
    Right,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum HoverDetail {
    Toggle(MenuToggleSide),
    GridButton(usize),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum MenuTooltipTarget {
    Entry(usize),
    GridButton(usize, usize),
}

impl MenuPopup {
    pub(super) fn new(
        request: PopupMenuPopupRequest,
        fonts: Option<FontContext>,
        appearance: AppearanceHandle,
        producer: PopupCommandProducer,
    ) -> Self {
        Self {
            screen_position: request.screen_position,
            request,
            hovered_index: None,
            active_index: None,
            cursor_position: Point::new(0.0, 0.0),
            open_submenu_index: None,
            child_source_id: None,
            tooltip_source_id: None,
            open_tooltip_target: None,
            window_id: None,
            monitor_bounds: None,
            scale_factor: 1.0,
            fonts,
            appearance,
            producer,
        }
    }

    pub(super) fn on_window_opened(&mut self, window: &dyn Window) {
        self.window_id = Some(window.id());
        self.scale_factor = window.scale_factor();
        // Anchored windows report a parent-relative outer position on Windows.
        // Screen-space submenu fallback calculations still need the actual client origin.
        self.screen_position = crate::window_surface_screen_position(window);
        self.monitor_bounds = window.current_monitor().and_then(|monitor| {
            let position = monitor.position()?;
            let size = monitor.current_video_mode()?.size();
            Some(ScreenBounds {
                top: position.y,
                right: position.x + size.width as i32,
                bottom: position.y + size.height as i32,
            })
        });
    }

    pub(super) fn popup_height(&self) -> f64 {
        (6.0 + self.entry_top(self.request.entries.len()) as f64 + 6.0).max(1.0)
    }

    pub(super) fn handle_focused(&mut self, focused: bool) -> PopupUpdate {
        if !focused {
            self.close_tooltip();
            // Menu blur is only a *request* to close the hierarchy. The application layer
            // defers this and cancels it again if focus remains somewhere inside the same
            // popup chain, which is what makes submenu transitions work reliably.
            return PopupUpdate::close_hierarchy();
        }
        PopupUpdate::none()
    }

    pub(super) fn handle_cursor_moved(&mut self, position: Point) -> PopupUpdate {
        let previous_hover_detail = self
            .hovered_index
            .and_then(|index| self.hover_detail_at(index, self.cursor_position));
        self.cursor_position = position;
        let hovered_index = self.hit_test(position);
        let next_hover_detail =
            hovered_index.and_then(|index| self.hover_detail_at(index, position));
        let changed = hovered_index != self.hovered_index
            || previous_hover_detail != next_hover_detail
            || self.active_index.is_some();
        self.hovered_index = hovered_index;
        if hovered_index.is_some() {
            self.active_index = None;
        }
        let submenu_changed = self.sync_submenu();
        let tooltip_changed = self.sync_tooltip();
        PopupUpdate::from(changed || submenu_changed || tooltip_changed)
    }

    pub(super) fn handle_mouse_input(
        &mut self,
        state: ElementState,
        button: MouseButton,
    ) -> PopupUpdate {
        if state != ElementState::Pressed {
            return PopupUpdate::none();
        }

        self.close_tooltip();

        if button != MouseButton::Left {
            return PopupUpdate::close();
        }

        let Some(index) = self.hit_test(self.cursor_position) else {
            return PopupUpdate::close();
        };

        if let Some(button_index) = self.action_grid_button_at(index, self.cursor_position) {
            return self.activate_action_grid_button(index, button_index);
        }

        if let Some(side) = self.toggle_side_at(index, self.cursor_position) {
            return self.activate_toggle(index, side);
        }

        if self.open_submenu(index) {
            return PopupUpdate::redraw_popup();
        }

        let Some((id, enabled)) = self.entry_action(index) else {
            return PopupUpdate::none();
        };

        if !enabled {
            return PopupUpdate::none();
        }

        self.request.handle.set_selected_action(id);
        PopupUpdate::close_hierarchy_with_owner_redraw()
    }

    pub(super) fn handle_keyboard_input(&mut self, event: &KeyEvent) -> PopupUpdate {
        if event.state != ElementState::Pressed {
            return PopupUpdate::none();
        }

        match event.logical_key.as_ref() {
            Key::Named(NamedKey::Escape) => PopupUpdate::close(),
            Key::Named(NamedKey::ArrowDown) => {
                let changed = self.move_active(1);
                let submenu_changed = self.sync_submenu();
                let tooltip_changed = self.sync_tooltip();
                PopupUpdate::from(changed || submenu_changed || tooltip_changed)
            }
            Key::Named(NamedKey::ArrowUp) => {
                let changed = self.move_active(-1);
                let submenu_changed = self.sync_submenu();
                let tooltip_changed = self.sync_tooltip();
                PopupUpdate::from(changed || submenu_changed || tooltip_changed)
            }
            Key::Named(NamedKey::Home) => {
                let changed = self.active_index != first_selectable_index(&self.request.entries)
                    || self.hovered_index.is_some();
                self.active_index = first_selectable_index(&self.request.entries);
                self.hovered_index = None;
                let submenu_changed = self.sync_submenu();
                let tooltip_changed = self.sync_tooltip();
                PopupUpdate::from(changed || submenu_changed || tooltip_changed)
            }
            Key::Named(NamedKey::End) => {
                let changed = self.active_index != last_selectable_index(&self.request.entries)
                    || self.hovered_index.is_some();
                self.active_index = last_selectable_index(&self.request.entries);
                self.hovered_index = None;
                let submenu_changed = self.sync_submenu();
                let tooltip_changed = self.sync_tooltip();
                PopupUpdate::from(changed || submenu_changed || tooltip_changed)
            }
            Key::Named(NamedKey::ArrowRight) => {
                let Some(index) = self.selected_entry() else {
                    return PopupUpdate::none();
                };
                self.close_tooltip();
                if matches!(
                    self.request.entries.get(index),
                    Some(PopupMenuEntry::Toggle { .. })
                ) {
                    self.activate_toggle(index, MenuToggleSide::Right)
                } else {
                    PopupUpdate::from(self.open_submenu(index))
                }
            }
            Key::Named(NamedKey::ArrowLeft) => {
                self.close_tooltip();
                if let Some(index) = self.selected_entry()
                    && matches!(
                        self.request.entries.get(index),
                        Some(PopupMenuEntry::Toggle { .. })
                    )
                {
                    return self.activate_toggle(index, MenuToggleSide::Left);
                }
                if self.request.is_submenu {
                    PopupUpdate::close()
                } else {
                    PopupUpdate::from(self.close_child_popup())
                }
            }
            Key::Named(NamedKey::Enter) => {
                let Some(index) = self.selected_entry() else {
                    return PopupUpdate::close();
                };
                self.close_tooltip();
                if let Some(side) = self.toggle_selected_side(index) {
                    return self.activate_toggle(index, side);
                }
                if self.open_submenu(index) {
                    return PopupUpdate::redraw_popup();
                }
                let Some((id, enabled)) = self.entry_action(index) else {
                    return PopupUpdate::close();
                };
                if !enabled {
                    return PopupUpdate::none();
                }
                self.request.handle.set_selected_action(id);
                PopupUpdate::close_hierarchy_with_owner_redraw()
            }
            _ => PopupUpdate::none(),
        }
    }

    pub(super) fn cursor_icon(&self) -> CursorIcon {
        if self
            .hovered_index
            .and_then(|index| self.entry_clickable(index))
            .unwrap_or(false)
        {
            CursorIcon::Pointer
        } else {
            CursorIcon::Default
        }
    }

    fn item_rect(&self, index: usize, width: f32) -> Rect {
        let top = 6.0 + self.entry_top(index);
        Rect::from_xywh(
            0.0,
            top,
            width,
            menu_entry_height(&self.request.entries[index]),
        )
    }

    fn entry_top(&self, end_index: usize) -> f32 {
        self.request
            .entries
            .iter()
            .take(end_index)
            .map(menu_entry_height)
            .sum()
    }

    fn hit_test(&self, point: Point) -> Option<usize> {
        self.request
            .entries
            .iter()
            .enumerate()
            .find_map(|(index, entry)| match entry {
                PopupMenuEntry::Action { .. }
                | PopupMenuEntry::Submenu { .. }
                | PopupMenuEntry::ButtonGrid { .. }
                | PopupMenuEntry::Toggle { .. }
                    if rect_contains(
                        self.item_rect(index, self.request.logical_width as f32),
                        point,
                    ) =>
                {
                    Some(index)
                }
                _ => None,
            })
    }

    fn entry_action(&self, index: usize) -> Option<(usize, bool)> {
        match self.request.entries.get(index)? {
            PopupMenuEntry::Action { id, enabled, .. } => Some((*id, *enabled)),
            PopupMenuEntry::Submenu { .. }
            | PopupMenuEntry::Header { .. }
            | PopupMenuEntry::ButtonGrid { .. }
            | PopupMenuEntry::Toggle { .. }
            | PopupMenuEntry::Separator => None,
        }
    }

    fn entry_clickable(&self, index: usize) -> Option<bool> {
        match self.request.entries.get(index)? {
            PopupMenuEntry::Action { enabled, .. } => Some(*enabled),
            PopupMenuEntry::ButtonGrid { buttons, .. } => Some(
                self.action_grid_button_at(index, self.cursor_position)
                    .and_then(|button_index| buttons.get(button_index))
                    .is_some_and(|button| button.enabled),
            ),
            PopupMenuEntry::Toggle { .. } => Some(true),
            PopupMenuEntry::Submenu { .. }
            | PopupMenuEntry::Header { .. }
            | PopupMenuEntry::Separator => None,
        }
    }

    fn move_active(&mut self, delta: i32) -> bool {
        let next = next_selectable_index(&self.request.entries, self.active_index, delta);
        let changed = next != self.active_index || self.hovered_index.is_some();
        self.active_index = next;
        self.hovered_index = None;
        changed
    }

    fn selected_entry(&self) -> Option<usize> {
        self.hovered_index.or(self.active_index)
    }

    fn submenu_entries(&self, index: usize) -> Option<(&[PopupMenuEntry], bool)> {
        match self.request.entries.get(index)? {
            PopupMenuEntry::Submenu {
                entries, enabled, ..
            } if !entries.is_empty() => Some((entries.as_slice(), *enabled)),
            _ => None,
        }
    }

    fn action_grid_button_at(&self, index: usize, point: Point) -> Option<usize> {
        let PopupMenuEntry::ButtonGrid { columns, buttons } = self.request.entries.get(index)?
        else {
            return None;
        };
        action_grid_button_rects(
            self.item_rect(index, self.request.logical_width as f32),
            *columns,
            buttons,
        )
        .iter()
        .enumerate()
        .find_map(|(index, rect)| rect_contains(*rect, point).then_some(index))
    }

    fn hover_detail_at(&self, index: usize, point: Point) -> Option<HoverDetail> {
        match self.request.entries.get(index)? {
            PopupMenuEntry::Toggle { .. } => {
                self.toggle_side_at(index, point).map(HoverDetail::Toggle)
            }
            PopupMenuEntry::ButtonGrid { .. } => self
                .action_grid_button_at(index, point)
                .map(HoverDetail::GridButton),
            _ => None,
        }
    }

    fn activate_action_grid_button(&mut self, index: usize, button_index: usize) -> PopupUpdate {
        let Some(PopupMenuEntry::ButtonGrid { buttons, .. }) = self.request.entries.get(index)
        else {
            return PopupUpdate::none();
        };
        let Some(button) = buttons.get(button_index) else {
            return PopupUpdate::none();
        };
        if !button.enabled {
            return PopupUpdate::none();
        }
        self.request.handle.set_selected_action(button.id);
        PopupUpdate::close_hierarchy_with_owner_redraw()
    }

    fn toggle_side_at(&self, index: usize, point: Point) -> Option<MenuToggleSide> {
        let PopupMenuEntry::Toggle { .. } = self.request.entries.get(index)? else {
            return None;
        };
        let toggle_rect =
            menu_toggle_rect(self.item_rect(index, self.request.logical_width as f32));
        if !rect_contains(toggle_rect, point) {
            return None;
        }

        Some(if point.x < toggle_rect.center_x() {
            MenuToggleSide::Left
        } else {
            MenuToggleSide::Right
        })
    }

    fn activate_toggle(&mut self, index: usize, side: MenuToggleSide) -> PopupUpdate {
        let Some(entry) = self.request.entries.get(index) else {
            return PopupUpdate::none();
        };
        let PopupMenuEntry::Toggle {
            left_id, right_id, ..
        } = entry
        else {
            return PopupUpdate::none();
        };
        self.request.handle.set_selected_action(match side {
            MenuToggleSide::Left => *left_id,
            MenuToggleSide::Right => *right_id,
        });
        PopupUpdate::close_hierarchy_with_owner_redraw()
    }

    fn toggle_selected_side(&self, index: usize) -> Option<MenuToggleSide> {
        let PopupMenuEntry::Toggle { selected_right, .. } = self.request.entries.get(index)? else {
            return None;
        };
        Some(if *selected_right {
            MenuToggleSide::Right
        } else {
            MenuToggleSide::Left
        })
    }
}

#[derive(Clone, Copy)]
struct ScreenBounds {
    top: i32,
    right: i32,
    bottom: i32,
}

fn menu_entry_height(entry: &PopupMenuEntry) -> f32 {
    match entry {
        PopupMenuEntry::Action { .. } | PopupMenuEntry::Submenu { .. } => 32.0,
        PopupMenuEntry::Header { .. } => 28.0,
        PopupMenuEntry::ButtonGrid { columns, buttons } => {
            let rows = buttons.len().max(1).div_ceil((*columns).max(1));
            28.0 * rows as f32 + 8.0 * rows.saturating_sub(1) as f32 + 8.0
        }
        PopupMenuEntry::Toggle { .. } => 40.0,
        PopupMenuEntry::Separator => 10.0,
    }
}

fn first_selectable_index(entries: &[PopupMenuEntry]) -> Option<usize> {
    entries
        .iter()
        .enumerate()
        .find_map(|(index, entry)| match entry {
            PopupMenuEntry::Action { enabled: true, .. }
            | PopupMenuEntry::Submenu { enabled: true, .. }
            | PopupMenuEntry::Toggle { .. } => Some(index),
            _ => None,
        })
}

fn last_selectable_index(entries: &[PopupMenuEntry]) -> Option<usize> {
    entries
        .iter()
        .enumerate()
        .rev()
        .find_map(|(index, entry)| match entry {
            PopupMenuEntry::Action { enabled: true, .. }
            | PopupMenuEntry::Submenu { enabled: true, .. }
            | PopupMenuEntry::Toggle { .. } => Some(index),
            _ => None,
        })
}

fn next_selectable_index(
    entries: &[PopupMenuEntry],
    current: Option<usize>,
    delta: i32,
) -> Option<usize> {
    let selectable = entries
        .iter()
        .enumerate()
        .filter_map(|(index, entry)| match entry {
            PopupMenuEntry::Action { enabled: true, .. }
            | PopupMenuEntry::Submenu { enabled: true, .. }
            | PopupMenuEntry::Toggle { .. } => Some(index),
            _ => None,
        })
        .collect::<Vec<_>>();

    if selectable.is_empty() {
        return None;
    }

    let current_index = current
        .and_then(|current| selectable.iter().position(|&index| index == current))
        .unwrap_or(0) as i32;
    let len = selectable.len() as i32;
    let next = (current_index + delta).rem_euclid(len) as usize;
    selectable.get(next).copied()
}

fn action_grid_button_rects(
    item_rect: Rect,
    columns: usize,
    buttons: &[PopupMenuButton],
) -> Vec<Rect> {
    if buttons.is_empty() {
        return Vec::new();
    }
    let grid_rect = menu_action_grid_rect(item_rect);
    let columns = columns.max(1).min(buttons.len());
    let rows = buttons.len().div_ceil(columns);
    let gap_x = 8.0;
    let gap_y = 8.0;
    let button_width = ((grid_rect.width() - gap_x * (columns.saturating_sub(1) as f32))
        / columns as f32)
        .max(1.0);
    let button_height =
        ((grid_rect.height() - gap_y * (rows.saturating_sub(1) as f32)) / rows as f32).max(1.0);
    buttons
        .iter()
        .enumerate()
        .map(|(index, _)| {
            let row = index / columns;
            let column = index % columns;
            let left = grid_rect.left + column as f32 * (button_width + gap_x);
            let top = grid_rect.top + row as f32 * (button_height + gap_y);
            let right = if column + 1 == columns {
                grid_rect.right
            } else {
                left + button_width
            };
            let bottom = if row + 1 == rows {
                grid_rect.bottom
            } else {
                top + button_height
            };
            Rect::from_xywh(left, top, (right - left).max(1.0), (bottom - top).max(1.0))
        })
        .collect()
}

fn menu_toggle_rect(item_rect: Rect) -> Rect {
    Rect::from_xywh(
        item_rect.left + 12.0,
        item_rect.top + 4.0,
        (item_rect.width() - 24.0).max(1.0),
        (item_rect.height() - 8.0).max(1.0),
    )
}

fn menu_action_grid_rect(item_rect: Rect) -> Rect {
    Rect::from_xywh(
        item_rect.left + 12.0,
        item_rect.top + 4.0,
        (item_rect.width() - 24.0).max(1.0),
        (item_rect.height() - 8.0).max(1.0),
    )
}
