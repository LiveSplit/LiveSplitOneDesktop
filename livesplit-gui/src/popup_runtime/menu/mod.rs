//! Menu state, input handling and row/control geometry.
//!
//! Child popup requests and placement live in children; painting lives in render.
//! The runner owns native hierarchy teardown and deferred focus resolution. Pointer
//! positions are popup-local logical units; stored screen positions are physical.
//! Keyboard row selection never opens descendants; Right/Enter explicitly enter
//! submenus. Toggle focus is a draft until Enter returns it to the opener.
//!
//! A menu is at most as tall as its request's `max_logical_height`, which
//! leaves room on the monitor it opens on; longer menus, such as many known
//! files, scroll their rows inside the padding with the wheel or touchpad,
//! and keyboard selection scrolls the selected row into view.

mod accessibility;
mod children;
mod grid_navigation;
mod grids;
mod render;

#[cfg(test)]
mod tests;

use crate::{
    AccessibilityBuilder, ClickSettings, FontContext, PopupValue, Window, WindowId,
    accesskit::{ActionRequest, NodeId},
    graphics::{Color, Point, Rect},
    input::{
        CursorIcon, ElementState, KeyEvent, MouseButton, MouseScrollDelta, ScrollSource, TouchPhase,
    },
    list_navigation::{RowDirection, wrapping_matching_row},
    platform::input::popup,
    popup_runtime::{
        PopupCommandProducer, PopupSourceId, PopupUpdate,
        content::{PopupAccessibilityInputs, PopupContent, PopupPaintInputs},
        geometry::rect_contains,
        material::PopupSurface,
    },
    theme::{Appearance, AppearanceHandle},
    widgets::{
        Icon, PopupMenuButton, PopupMenuEntry, PopupMenuInitialSelection, PopupMenuPopupRequest,
        TooltipDelay,
    },
};
use dpi::{LogicalSize, PhysicalPosition};
use std::time::{Duration, Instant};

pub(crate) struct MenuPopup {
    pointer: popup::Pointer,
    pub(crate) request: PopupMenuPopupRequest,
    hovered_index: Option<usize>,
    keyboard_selection: Option<KeyboardSelection>,
    cursor_position: Point,
    /// Hover can be absent over a separator while the pointer is still inside.
    pointer_inside: bool,
    /// How far the rows are scrolled up, in logical pixels; zero unless the
    /// entries are taller than the menu may be.
    scroll_offset: f32,
    pub(crate) open_submenu_index: Option<usize>,
    pub(crate) child_source_id: Option<PopupSourceId>,
    pub(crate) tooltip_source_id: Option<PopupSourceId>,
    pub(crate) open_tooltip_target: Option<MenuTooltipTarget>,
    // Only explanatory row help waits. Retain its target and original hover
    // instant so live system timing updates can move the deadline without
    // resetting hover or delivering a previous row's help after selection changes.
    pending_tooltip: Option<PendingTooltip>,
    // The presenter can round the requested width to a physical pixel. Keep
    // the actual text layout result for each painted row at that width.
    painted_width: Option<f32>,
    clipped_captions: Vec<Option<bool>>,
    /// The pointer heading for the open submenu across other rows (see
    /// `sync_hover_submenu_at`).
    submenu_aim: Option<SubmenuAim>,
    /// Where the open submenu is, in this menu's logical coordinates.
    child_rect: Option<Rect>,
    /// Where this menu's surface is on screen, if the platform tells; see
    /// `child_opened`.
    known_screen_position: Option<PhysicalPosition<i32>>,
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
    // Build on first paint, whose explicit palette may differ from the owner
    // snapshot. Selection stays in the parent when presentation is rebuilt.
    grid_controls: Option<grids::Controls>,
    // One compiled icon per entry that shows one, built on first paint like
    // the grid controls. Entries are immutable once a menu paints, and an
    // icon's geometry does not depend on the palette, so later paints only
    // recolor and place them; this keeps parsing and outline construction
    // (see `Icon`) out of every redraw.
    entry_icons: Option<Vec<Option<Icon>>>,
}

impl PopupContent for MenuPopup {
    fn panel_fill(&self, appearance: Appearance) -> Color {
        appearance.panel_fill_color()
    }

    fn logical_size(&self) -> LogicalSize<f64> {
        LogicalSize::new(self.request.logical_width.max(1.0), self.popup_height())
    }

    fn next_update_at(&self) -> Option<Instant> {
        let switch = self.submenu_aim.map(|aim| aim.moved + SUBMENU_AIM_TIMEOUT);

        match (self.pending_tooltip_deadline(), switch) {
            (Some(tooltip), Some(switch)) => Some(tooltip.min(switch)),
            (tooltip, switch) => tooltip.or(switch),
        }
    }

    fn handle_update(&mut self, now: Instant) -> PopupUpdate {
        let submenu_changed = self.sync_hover_submenu_at(now, None);
        let tooltip_changed = self.sync_tooltip_at(now);
        PopupUpdate::from(submenu_changed || tooltip_changed)
    }

    fn handle_focused(&mut self, focused: bool) -> PopupUpdate {
        Self::handle_focused(self, focused)
    }

    fn handle_cursor_moved(&mut self, position: Point) -> PopupUpdate {
        Self::handle_cursor_moved(self, position)
    }

    fn handle_cursor_left(&mut self) -> PopupUpdate {
        self.pointer_inside = false;
        // Preserve the highlighted parent row while entering its submenu, but
        // never show delayed help for a pointer that has left this surface.
        // A pointer that crossed other rows on its way into the submenu has
        // reached it: the submenu stays, and its row is highlighted again.
        let mut changed = self.close_tooltip();

        if self.child_source_id.is_some() && self.open_submenu_index.is_some() {
            self.submenu_aim = None;
            changed |= self.hovered_index != self.open_submenu_index;
            self.hovered_index = self.open_submenu_index;
        }

        PopupUpdate::from(changed)
    }

    fn handle_mouse_input(
        &mut self,
        state: ElementState,
        button: MouseButton,
        _position: Option<Point>,
        _click_settings: ClickSettings,
    ) -> PopupUpdate {
        Self::handle_mouse_input(self, state, button)
    }

    fn handle_keyboard_input(&mut self, event: &KeyEvent) -> PopupUpdate {
        Self::handle_keyboard_input(self, event)
    }

    fn handle_mouse_wheel(
        &mut self,
        delta: &MouseScrollDelta,
        _phase: TouchPhase,
        _source: ScrollSource,
    ) -> PopupUpdate {
        Self::handle_mouse_wheel(self, delta)
    }

    fn accessibility(
        &self,
        builder: &mut AccessibilityBuilder,
        _inputs: PopupAccessibilityInputs<'_>,
    ) -> Vec<NodeId> {
        self.accessibility_nodes(builder)
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> PopupUpdate {
        self.handle_accessibility_request(path, request)
    }

    fn render(
        &mut self,
        canvas: &crate::graphics::Canvas,
        fonts: &FontContext,
        width: f32,
        height: f32,
        _caret_visible: bool,
        paint: PopupPaintInputs<'_>,
    ) -> crate::GuiResult<()> {
        Self::render(
            self,
            canvas,
            fonts,
            width,
            height,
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MenuToggleSide {
    Left,
    Right,
}

// A composite control's focused cell must travel with its row. Keeping them in
// one target prevents a toggle draft or grid action from leaking into another row.
#[derive(Clone, Copy, PartialEq, Eq)]
enum KeyboardSelection {
    Entry(usize),
    Toggle { index: usize, side: MenuToggleSide },
    GridButton { index: usize, button: usize },
}

impl KeyboardSelection {
    fn index(self) -> usize {
        match self {
            Self::Entry(index) | Self::Toggle { index, .. } | Self::GridButton { index, .. } => {
                index
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum HoverDetail {
    Toggle(MenuToggleSide),
    GridButton(usize),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum MenuTooltipTarget {
    Entry(usize),
    GridButton(usize, usize),
}

/// A pointer heading for the open submenu after leaving its row.
#[derive(Clone, Copy)]
struct SubmenuAim {
    /// Where the pointer left the submenu's row; the safe triangle starts
    /// just behind it.
    origin: Point,
    /// When it last moved inside the triangle.
    moved: Instant,
}

#[derive(Clone, Copy)]
struct PendingTooltip {
    target: MenuTooltipTarget,
    started: Instant,
    // Keep policy, rather than resolved duration or paint style. Deadline scans
    // only read the timing cell; they do not reconstruct a theme's full style.
    delay: TooltipDelay,
}

impl MenuPopup {
    pub(crate) fn new(
        request: PopupMenuPopupRequest,
        fonts: Option<FontContext>,
        appearance: AppearanceHandle,
        producer: PopupCommandProducer,
    ) -> Self {
        let select_first = matches!(
            request.initial_selection,
            PopupMenuInitialSelection::FirstSelectable
        );

        let mut menu = Self {
            pointer: popup::Pointer::default(),
            screen_position: request.screen_position,
            request,
            hovered_index: None,
            keyboard_selection: None,
            cursor_position: Point::new(0.0, 0.0),
            pointer_inside: false,
            scroll_offset: 0.0,
            open_submenu_index: None,
            child_source_id: None,
            tooltip_source_id: None,
            open_tooltip_target: None,
            pending_tooltip: None,
            painted_width: None,
            clipped_captions: Vec::new(),
            submenu_aim: None,
            child_rect: None,
            known_screen_position: None,
            window_id: None,
            monitor_bounds: None,
            scale_factor: 1.0,
            fonts,
            appearance,
            producer,
            grid_controls: None,
            entry_icons: None,
        };

        if select_first {
            menu.select_keyboard_entry(first_selectable_index(&menu.request.entries));
        }

        menu
    }

    pub(crate) fn on_window_opened(&mut self, window: &Window) {
        self.window_id = Some(window.id());
        self.refresh_geometry(window);
        // A keyboard-opened submenu already has a selection, but help can
        // only open once the menu has its own native window to parent it.
        self.sync_tooltip();
    }

    pub(crate) fn refresh_geometry(&mut self, window: &Window) {
        self.scale_factor = window.scale_factor();
        // Anchored windows report a parent-relative outer position on Windows.
        // Screen-space submenu fallback calculations still need the actual client origin.
        self.known_screen_position = window.known_surface_screen_position();
        self.screen_position = self
            .known_screen_position
            .unwrap_or_else(|| window.surface_screen_position());
        self.monitor_bounds = window
            .popup_area()
            .map(|(position, size)| ScreenBounds {
                left: position.x,
                top: position.y,
                right: position.x + size.width as i32,
                bottom: position.y + size.height as i32,
            })
            .or(self.monitor_bounds);

        if let Some(bounds) = self.monitor_bounds {
            let limit = menu_height_limit((bounds.bottom - bounds.top) as u32, self.scale_factor);
            self.request.max_logical_height = Some(
                self.request
                    .max_logical_height
                    .map_or(limit, |current| current.min(limit)),
            );
        }
    }

    pub(crate) fn popup_height(&self) -> f64 {
        let content = self.content_height();
        self.request
            .max_logical_height
            .map_or(content, |limit| content.min(limit))
            .max(1.0)
    }

    /// The height every entry needs, with the padding above and below.
    fn content_height(&self) -> f64 {
        f64::from(MENU_PADDING + self.entry_top(self.request.entries.len()) + MENU_PADDING)
    }

    fn max_scroll_offset(&self) -> f32 {
        (self.content_height() - self.popup_height()).max(0.0) as f32
    }

    /// The part of the menu rows are visible in: inside the padding.
    fn rows_viewport(&self, width: f32) -> Rect {
        let height = self.popup_height() as f32;
        Rect::from_xywh(
            0.0,
            MENU_PADDING,
            width,
            (height - 2.0 * MENU_PADDING).max(0.0),
        )
    }

    /// Scroll the rows by the wheel or touchpad. Rows move under a pointer
    /// that may hold still, so its row is found again, and a submenu or help
    /// opened beside a row that moved closes.
    pub(crate) fn handle_mouse_wheel(&mut self, delta: &MouseScrollDelta) -> PopupUpdate {
        let amount = match delta {
            MouseScrollDelta::LineDelta { lines: (_, y), .. } => *y * WHEEL_LINE_HEIGHT,
            MouseScrollDelta::PixelDelta(delta) => delta.y as f32,
        };
        let next = (self.scroll_offset - amount).clamp(0.0, self.max_scroll_offset());

        if (next - self.scroll_offset).abs() <= f32::EPSILON {
            return PopupUpdate::none();
        }

        self.scroll_offset = next;
        self.close_child_popup();
        self.close_tooltip();

        if self.pointer_inside {
            self.hovered_index = self.hit_test(self.cursor_position);
            self.keyboard_selection = None;
        }

        PopupUpdate::from(true)
    }

    /// Scroll so that the entry at `index` is entirely visible.
    fn scroll_into_view(&mut self, index: usize) {
        let Some(entry) = self.request.entries.get(index) else {
            return;
        };
        let top = self.entry_top(index);
        let bottom = top + menu_entry_height(entry);
        let visible = self
            .rows_viewport(self.request.logical_width as f32)
            .height();

        if top < self.scroll_offset {
            self.scroll_offset = top;
        } else if bottom > self.scroll_offset + visible {
            self.scroll_offset = bottom - visible;
        }

        self.scroll_offset = self.scroll_offset.clamp(0.0, self.max_scroll_offset());
    }

    pub(crate) fn handle_focused(&mut self, focused: bool) -> PopupUpdate {
        if !focused {
            self.close_tooltip();
            // Menu blur is only a *request* to close the hierarchy. The application layer
            // defers this and cancels it again if focus remains somewhere inside the same
            // popup chain, which is what makes submenu transitions work reliably.
            return PopupUpdate::close_hierarchy();
        }

        PopupUpdate::none()
    }

    pub(crate) fn handle_cursor_moved(&mut self, position: Point) -> PopupUpdate {
        self.pointer_inside = true;
        let previous_hover_detail = self
            .hovered_index
            .and_then(|index| self.hover_detail_at(index, self.cursor_position));
        let previous = self.cursor_position;
        self.cursor_position = position;
        let hovered_index = self.hit_test(position);
        let next_hover_detail =
            hovered_index.and_then(|index| self.hover_detail_at(index, position));
        let changed = hovered_index != self.hovered_index
            || previous_hover_detail != next_hover_detail
            || self.keyboard_selection.is_some();
        self.hovered_index = hovered_index;

        if hovered_index.is_some() {
            self.keyboard_selection = None;
        }

        let submenu_changed =
            self.sync_hover_submenu_at(Instant::now(), Some((previous, position)));
        let tooltip_changed = self.sync_tooltip();
        PopupUpdate::from(changed || submenu_changed || tooltip_changed)
    }

    pub(crate) fn handle_mouse_input(
        &mut self,
        state: ElementState,
        button: MouseButton,
    ) -> PopupUpdate {
        match self.pointer.action(popup::Kind::Menu, state, button) {
            popup::PointerAction::None => return PopupUpdate::none(),
            popup::PointerAction::Cancel => return PopupUpdate::close(),
            popup::PointerAction::Track => {
                self.close_tooltip();
                return self.handle_cursor_moved(self.cursor_position);
            }
            popup::PointerAction::Accept => {}
        }

        self.close_tooltip();

        let Some(index) = self.hit_test(self.cursor_position) else {
            return PopupUpdate::close();
        };

        if let Some(button_index) = self.action_grid_button_at(index, self.cursor_position) {
            return self.activate_action_grid_button(index, button_index);
        }

        if let Some(side) = self.toggle_side_at(index, self.cursor_position) {
            return self.activate_toggle(index, side);
        }

        if self.open_submenu(index, PopupMenuInitialSelection::None) {
            return PopupUpdate::redraw_popup();
        }

        let Some((id, enabled)) = self.entry_action(index) else {
            return PopupUpdate::none();
        };

        if !enabled {
            return PopupUpdate::none();
        }

        PopupUpdate::close_hierarchy_with_owner_redraw().with_result(PopupValue::Menu(id))
    }

    pub(crate) fn handle_keyboard_input(&mut self, event: &KeyEvent) -> PopupUpdate {
        if event.state != ElementState::Pressed {
            return PopupUpdate::none();
        }

        match popup::key_action(popup::Kind::Menu, event) {
            popup::KeyAction::Cancel => PopupUpdate::close(),
            popup::KeyAction::Next => {
                let changed = self.move_active(RowDirection::Next);
                let submenu_changed = self.close_child_popup();
                let tooltip_changed = self.sync_tooltip();
                PopupUpdate::from(changed || submenu_changed || tooltip_changed)
            }
            popup::KeyAction::Previous => {
                let changed = self.move_active(RowDirection::Previous);
                let submenu_changed = self.close_child_popup();
                let tooltip_changed = self.sync_tooltip();
                PopupUpdate::from(changed || submenu_changed || tooltip_changed)
            }
            popup::KeyAction::First => {
                let changed =
                    self.select_keyboard_entry(first_selectable_index(&self.request.entries));
                let submenu_changed = self.close_child_popup();
                let tooltip_changed = self.sync_tooltip();
                PopupUpdate::from(changed || submenu_changed || tooltip_changed)
            }
            popup::KeyAction::Last => {
                let changed = self.select_keyboard_edge(
                    last_selectable_index(&self.request.entries),
                    RowDirection::Previous,
                );

                let submenu_changed = self.close_child_popup();
                let tooltip_changed = self.sync_tooltip();
                PopupUpdate::from(changed || submenu_changed || tooltip_changed)
            }
            popup::KeyAction::Right => self.navigate_horizontal(MenuToggleSide::Right),
            popup::KeyAction::Left => self.navigate_horizontal(MenuToggleSide::Left),
            popup::KeyAction::Accept => {
                let Some(index) = self.selected_entry() else {
                    return PopupUpdate::close();
                };

                self.close_tooltip();

                if let Some(side) = self
                    .keyboard_toggle_side(index)
                    .or_else(|| self.toggle_selected_side(index))
                {
                    return self.activate_toggle(index, side);
                }

                if let Some(button) = self.keyboard_grid_button(index) {
                    return self.activate_action_grid_button(index, button);
                }

                if matches!(
                    self.request.entries.get(index),
                    Some(PopupMenuEntry::ButtonGrid { .. })
                ) {
                    return self
                        .action_grid_button_at(index, self.cursor_position)
                        .map_or_else(PopupUpdate::none, |button| {
                            self.activate_action_grid_button(index, button)
                        });
                }

                if self.open_submenu(index, PopupMenuInitialSelection::FirstSelectable) {
                    return PopupUpdate::redraw_popup();
                }

                let Some((id, enabled)) = self.entry_action(index) else {
                    return PopupUpdate::close();
                };

                if !enabled {
                    return PopupUpdate::none();
                }

                PopupUpdate::close_hierarchy_with_owner_redraw().with_result(PopupValue::Menu(id))
            }
            _ => PopupUpdate::none(),
        }
    }

    fn navigate_horizontal(&mut self, side: MenuToggleSide) -> PopupUpdate {
        let index = self.selected_entry();

        if let Some(index) = index
            && let Some(PopupMenuEntry::ButtonGrid { columns, buttons }) =
                self.request.entries.get(index)
        {
            let current = self
                .keyboard_grid_button(index)
                .or_else(|| {
                    self.action_grid_button_at(index, self.cursor_position)
                        .filter(|&button| buttons[button].enabled)
                })
                .or_else(|| grid_navigation::enabled_edge(buttons, RowDirection::Next));

            let direction = match side {
                MenuToggleSide::Left => RowDirection::Previous,
                MenuToggleSide::Right => RowDirection::Next,
            };

            let next = current.map(|button| KeyboardSelection::GridButton {
                index,
                button: grid_navigation::horizontal_neighbor(buttons, *columns, button, direction)
                    .unwrap_or(button),
            });
            let changed = self.set_keyboard_selection(next);
            // Keep the open tooltip at a clamped edge. Repeated arrow keys
            // must not destroy/recreate a native window for an unchanged target.
            let tooltip_changed = self.sync_tooltip();
            return PopupUpdate::from(changed || tooltip_changed);
        }

        let tooltip_changed = self.close_tooltip();

        if let Some(index) = index
            && self.toggle_selected_side(index).is_some()
        {
            // Arrow keys only move focus between the two choices. The persisted
            // selection and owner action stay untouched until Enter, so Escape
            // can dismiss the menu without changing the timing method.
            let next = Some(KeyboardSelection::Toggle { index, side });
            let changed = self.keyboard_selection != next || self.hovered_index.is_some();
            self.keyboard_selection = next;
            self.hovered_index = None;
            return PopupUpdate::from(changed || tooltip_changed);
        }

        let changed = match side {
            MenuToggleSide::Right => index.is_some_and(|index| {
                self.open_submenu(index, PopupMenuInitialSelection::FirstSelectable)
            }),
            MenuToggleSide::Left if self.request.is_submenu() => return PopupUpdate::close(),
            MenuToggleSide::Left => self.close_child_popup(),
        };

        PopupUpdate::from(changed || tooltip_changed)
    }

    pub(crate) fn cursor_icon(&self) -> CursorIcon {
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
        let top = MENU_PADDING + self.entry_top(index) - self.scroll_offset;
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
        // Rows scrolled under the padding are not visible there.
        if !rect_contains(self.rows_viewport(self.request.logical_width as f32), point) {
            return None;
        }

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

    fn move_active(&mut self, direction: RowDirection) -> bool {
        if let Some(KeyboardSelection::GridButton { index, button }) = self.keyboard_selection
            && let Some(PopupMenuEntry::ButtonGrid { columns, buttons }) =
                self.request.entries.get(index)
            && let Some(button) =
                grid_navigation::vertical_neighbor(buttons, *columns, button, direction)
        {
            return self
                .set_keyboard_selection(Some(KeyboardSelection::GridButton { index, button }));
        }

        let next = next_selectable_index(&self.request.entries, self.keyboard_index(), direction);
        self.select_keyboard_edge(next, direction)
    }

    fn select_keyboard_entry(&mut self, index: Option<usize>) -> bool {
        self.select_keyboard_edge(index, RowDirection::Next)
    }

    fn select_keyboard_edge(&mut self, index: Option<usize>, direction: RowDirection) -> bool {
        let next = index.and_then(|index| match self.request.entries.get(index) {
            Some(PopupMenuEntry::ButtonGrid { buttons, .. }) => {
                grid_navigation::enabled_edge(buttons, direction)
                    .map(|button| KeyboardSelection::GridButton { index, button })
            }
            _ => Some(match self.toggle_selected_side(index) {
                Some(side) => KeyboardSelection::Toggle { index, side },
                None => KeyboardSelection::Entry(index),
            }),
        });
        self.set_keyboard_selection(next)
    }

    fn set_keyboard_selection(&mut self, next: Option<KeyboardSelection>) -> bool {
        let offset = self.scroll_offset;
        let changed = next != self.keyboard_selection || self.hovered_index.is_some();
        self.keyboard_selection = next;
        self.hovered_index = None;

        if let Some(selection) = next {
            self.scroll_into_view(selection.index());
        }

        changed || (self.scroll_offset - offset).abs() > f32::EPSILON
    }

    fn keyboard_index(&self) -> Option<usize> {
        self.keyboard_selection.map(KeyboardSelection::index)
    }

    fn keyboard_toggle_side(&self, index: usize) -> Option<MenuToggleSide> {
        match self.keyboard_selection {
            Some(KeyboardSelection::Toggle {
                index: active,
                side,
            }) if self.hovered_index.is_none() && active == index => Some(side),
            Some(_) | None => None,
        }
    }

    fn keyboard_grid_button(&self, index: usize) -> Option<usize> {
        match self.keyboard_selection {
            Some(KeyboardSelection::GridButton {
                index: active,
                button,
            }) if self.hovered_index.is_none() && active == index => Some(button),
            Some(_) | None => None,
        }
    }

    fn selected_entry(&self) -> Option<usize> {
        self.hovered_index.or_else(|| self.keyboard_index())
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

        PopupUpdate::close_hierarchy_with_owner_redraw().with_result(PopupValue::Menu(button.id))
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

        let action = match side {
            MenuToggleSide::Left => *left_id,
            MenuToggleSide::Right => *right_id,
        };

        PopupUpdate::close_hierarchy_with_owner_redraw().with_result(PopupValue::Menu(action))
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

/// The monitor showing a menu, in physical screen pixels.
#[derive(Clone, Copy)]
struct ScreenBounds {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

/// The space above the first row and below the last, in logical pixels.
const MENU_PADDING: f32 = 6.0;

/// The space a menu that would not fit leaves free above and below it on
/// its monitor, in logical pixels, so it reads as a menu rather than as a
/// window covering the screen.
const MENU_SCREEN_MARGIN: f64 = 8.0;

/// How far one wheel line scrolls a menu, in logical pixels: one action
/// row, as the dropdown list scrolls by one of its rows.
const WHEEL_LINE_HEIGHT: f32 = 32.0;

/// The tallest a menu opening on a monitor `monitor_height` physical pixels
/// tall at `scale_factor` may be, in logical pixels: the monitor less
/// `MENU_SCREEN_MARGIN` above and below, but at least one row, so a menu
/// always shows something to scroll.
pub(crate) fn menu_height_limit(monitor_height: u32, scale_factor: f64) -> f64 {
    let rows = f64::from(monitor_height) / scale_factor - 2.0 * MENU_SCREEN_MARGIN;
    rows.max(f64::from(2.0 * MENU_PADDING + WHEEL_LINE_HEIGHT))
}

/// How far a submenu overlaps the menu it opens from, in logical pixels, so
/// the two read as connected.
const SUBMENU_OVERLAP: f32 = 8.0;

/// How long a pointer that stopped while heading for the open submenu, over
/// another row, keeps the submenu before that row takes over. It only runs
/// while the pointer rests inside the safe triangle (see
/// `sync_hover_submenu_at`); moving anywhere else switches at once. 300 ms
/// is the delay of jQuery-menu-aim, the widely copied safe-triangle menu,
/// long enough to bridge a pause in a diagonal move.
const SUBMENU_AIM_TIMEOUT: Duration = Duration::from_millis(300);

/// Where a row's label starts, in logical pixels: after the left margin, and
/// after the icon column when any row of the menu has an icon.
const LABEL_X: f32 = 14.0;
const ICON_LABEL_X: f32 = 42.0;
/// The space right of a label: the row's margin, wider in a submenu row,
/// whose chevron sits there.
const LABEL_TRAILING: f32 = 14.0;
const SUBMENU_LABEL_TRAILING: f32 = 28.0;
/// The space a dirty indicator takes beside its row's label.
const DIRTY_INDICATOR_WIDTH: f32 = 14.0;
/// Row labels' font size, in logical pixels.
const LABEL_FONT_SIZE: f32 = 14.0;
/// The widest a submenu grows to fit its labels, in logical pixels. Labels
/// are authored content (game and category names, comparisons) and can be
/// arbitrarily long; beyond this a menu would cover much of a small screen,
/// so longer labels end in an ellipsis instead. A narrower monitor lowers it
/// to its own width.
const MAX_SUBMENU_WIDTH: f64 = 480.0;

/// Where `entry`'s label starts.
fn label_x(has_icons: bool) -> f32 {
    if has_icons { ICON_LABEL_X } else { LABEL_X }
}

/// The part of a row's width its label cannot use. Rendering subtracts it
/// from the row's width and submenu sizing adds it to the label's, so a
/// submenu sized for a label lays that label out on one line without cutting
/// it short.
fn label_inset(entry: &PopupMenuEntry, has_icons: bool) -> f32 {
    let trailing = if matches!(entry, PopupMenuEntry::Submenu { .. }) {
        SUBMENU_LABEL_TRAILING
    } else {
        LABEL_TRAILING
    };
    let indicator = if entry.dirty() {
        DIRTY_INDICATOR_WIDTH
    } else {
        0.0
    };

    label_x(has_icons) + trailing + indicator.max(1.0)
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
    entries.iter().position(is_selectable_entry)
}

fn last_selectable_index(entries: &[PopupMenuEntry]) -> Option<usize> {
    entries.iter().rposition(is_selectable_entry)
}

fn is_selectable_entry(entry: &PopupMenuEntry) -> bool {
    if let PopupMenuEntry::ButtonGrid { buttons, .. } = entry {
        return buttons.iter().any(|button| button.enabled);
    }

    matches!(
        entry,
        PopupMenuEntry::Action { enabled: true, .. }
            | PopupMenuEntry::Submenu { enabled: true, .. }
            | PopupMenuEntry::Toggle { .. }
    )
}

fn next_selectable_index(
    entries: &[PopupMenuEntry],
    current: Option<usize>,
    direction: RowDirection,
) -> Option<usize> {
    // Starting selection enters at the requested edge; only an existing eligible
    // row is stepped past. Otherwise the first Down would skip the first item.
    let Some(current) =
        current.filter(|&index| entries.get(index).is_some_and(is_selectable_entry))
    else {
        return match direction {
            RowDirection::Next => first_selectable_index(entries),
            RowDirection::Previous => last_selectable_index(entries),
        };
    };

    wrapping_matching_row(entries, current, direction, is_selectable_entry)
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
