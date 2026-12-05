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
//! and keyboard selection scrolls the selected row into view. Whole wheel
//! notches glide like the dropdown's rows and scroll containers do, so every
//! scrolling surface moves the same way.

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
    appearance::theme::{Appearance, AppearanceHandle, TextScale},
    graphics::{Color, Point, Rect},
    interaction::{
        bindings::popup,
        events::{
            CursorIcon, ElementState, KeyEvent, MouseButton, MouseScrollDelta, ScrollSource,
            TouchPhase,
        },
        list_navigation::{RowDirection, wrapping_matching_row},
        scroll::{Glide, visible_document_offset, wheel},
    },
    popup::{
        PopupCommandProducer, PopupUpdate,
        content::{
            PopupAccessibilityInputs, PopupContent, PopupPaintInputs,
            menu_pointer::{MenuPointer, MenuTarget, PointerMenu},
        },
        drawing::material::PopupSurface,
    },
    widgets::{
        Icon, MenuToggleSide, PopupMenuButton, PopupMenuEntry, PopupMenuInitialSelection,
        PopupMenuPopupRequest, TooltipDelay,
        overlays::{
            popup_menu::geometry::{
                ACTION_ROW_HEIGHT, LABEL_MARGIN, MENU_PADDING, SEPARATOR_HEIGHT, WHEEL_LINE_HEIGHT,
                label_x, menu_height_limit,
            },
            source::PopupSourceId,
        },
    },
};
use dpi::{LogicalSize, PhysicalPosition};
use std::time::{Duration, Instant};

pub(crate) struct MenuPopup {
    pointer: MenuPointer<usize>,
    pub(crate) request: PopupMenuPopupRequest,
    hovered_index: Option<usize>,
    keyboard_selection: Option<KeyboardSelection>,
    /// How far the rows are scrolled up, in logical pixels; zero unless the
    /// entries are taller than the menu may be.
    scroll_offset: f32,
    /// Whether whole wheel notches glide: where the platform does, unless the
    /// user prefers reduced motion. Sampled when the menu opens, like the rest
    /// of its geometry.
    wheel_glide: bool,
    // Wheel notches gliding toward their target (see `scroll::Glide`).
    // Keyboard selection, which reveals its row, cancels it.
    glide: Glide,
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
    // Geometry belongs to the opening snapshot. A scale change dismisses the
    // popup tree before its owner rebuilds controls and opens new descendants.
    text_scale: TextScale,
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

impl PointerMenu for MenuPopup {
    type Command = usize;

    fn menu_pointer(&mut self) -> &mut MenuPointer<Self::Command> {
        &mut self.pointer
    }

    fn track_menu_pointer(&mut self, position: Point) -> PopupUpdate {
        self.handle_cursor_moved(position)
    }

    fn activate_menu_target(&mut self, target: MenuTarget<Self::Command>) -> PopupUpdate {
        target.activate(menu_action, |index| {
            PopupUpdate::from(self.enter_submenu(index, PopupMenuInitialSelection::None))
        })
    }

    fn dismiss_pointer_help(&mut self) {
        self.close_tooltip();
    }
}

impl PopupContent for MenuPopup {
    fn panel_fill(&self, appearance: Appearance) -> Color {
        appearance.panel_fill_color()
    }

    fn prepare(&mut self, _fonts: &FontContext) -> crate::GuiResult<()> {
        // The opener has supplied its monitor bounds by now. Preserve the
        // caller's normal width, but let larger text use available work area.
        // Submenus already measure their entries before computing their anchor.
        if self.text_scale.is_enlarged() && !self.request.is_submenu() {
            self.request.logical_width = self.measured_width(&self.request.entries);
        }
        Ok(())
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

    fn handle_frame(&mut self, now: Instant, _: &Window) -> PopupUpdate {
        self.handle_update(now)
    }

    fn handle_focused(&mut self, focused: bool) -> PopupUpdate {
        Self::handle_focused(self, focused)
    }

    fn handle_cursor_moved(&mut self, position: Point, _window: &crate::Window) -> PopupUpdate {
        Self::handle_cursor_moved(self, position)
    }

    fn handle_cursor_left(&mut self) -> PopupUpdate {
        self.pointer.leave();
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
        position: Option<Point>,
        _click_settings: ClickSettings,
        _source: Option<&dyn crate::TextDragSource>,
    ) -> PopupUpdate {
        self.menu_mouse_input(state, button, position)
    }

    fn handle_keyboard_input(&mut self, event: &KeyEvent) -> PopupUpdate {
        Self::handle_keyboard_input(self, event)
    }

    fn handle_mouse_wheel(
        &mut self,
        delta: &MouseScrollDelta,
        _phase: TouchPhase,
        source: ScrollSource,
    ) -> PopupUpdate {
        Self::handle_mouse_wheel(self, delta, source)
    }

    fn animating(&self) -> bool {
        self.glide.is_active()
    }

    fn advance_frame(&mut self, now: Instant) {
        if let Some(offset) = self
            .glide
            .advance(now, self.scroll_offset, self.max_scroll_offset())
        {
            self.scroll_rows_to(offset);
        }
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
    fn handle_update(&mut self, now: Instant) -> PopupUpdate {
        let submenu_changed = self.sync_hover_submenu_at(now, None);
        let tooltip_changed = self.sync_tooltip_at(now);
        PopupUpdate::from(submenu_changed || tooltip_changed)
    }

    pub(crate) fn new(
        request: PopupMenuPopupRequest,
        fonts: Option<FontContext>,
        appearance: AppearanceHandle,
        producer: PopupCommandProducer,
        wheel_glides: bool,
    ) -> Self {
        let select_first = matches!(
            request.initial_selection,
            PopupMenuInitialSelection::FirstSelectable
        );

        let mut menu = Self {
            pointer: MenuPointer::default(),
            screen_position: request.screen_position,
            request,
            hovered_index: None,
            keyboard_selection: None,
            scroll_offset: 0.0,
            wheel_glide: appearance.get().wheel_glide(wheel_glides),
            glide: Glide::default(),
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
            text_scale: appearance.get().text_scale(),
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
            self.limit_height(menu_height_limit(
                (bounds.bottom - bounds.top) as u32,
                self.scale_factor,
            ));
        }
    }

    fn limit_height(&mut self, limit: f64) {
        if self
            .request
            .max_logical_height
            .is_none_or(|current| limit < current)
        {
            self.request.max_logical_height = Some(limit);
            self.refresh_pointer_target();
        }
    }

    pub(crate) fn popup_height(&self) -> f64 {
        self.popup_height_for(self.content_height())
    }

    /// The popup's height for rows that need `content`: limited by the
    /// monitor, but never collapsed to nothing.
    fn popup_height_for(&self, content: f64) -> f64 {
        self.request
            .max_logical_height
            .map_or(content, |limit| content.min(limit))
            .max(1.0)
    }

    /// The height every entry needs, with the padding above and below.
    fn content_height(&self) -> f64 {
        f64::from(MENU_PADDING + self.entry_top(self.request.entries.len()) + MENU_PADDING)
    }

    // Every glide frame asks for this bound, so the rows are summed once.
    fn max_scroll_offset(&self) -> f32 {
        let content = self.content_height();
        (content - self.popup_height_for(content)).max(0.0) as f32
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

    /// Scroll the rows by the wheel or touchpad. Whole notches glide on the
    /// following frames where the platform and the motion preference allow
    /// it; everything else lands at once.
    pub(crate) fn handle_mouse_wheel(
        &mut self,
        delta: &MouseScrollDelta,
        source: ScrollSource,
    ) -> PopupUpdate {
        let amount = match delta {
            MouseScrollDelta::LineDelta { lines: (_, y), .. } => *y * WHEEL_LINE_HEIGHT,
            MouseScrollDelta::PixelDelta(delta) => delta.y as f32,
        };

        if self.wheel_glide && wheel::glides(delta, source) {
            let changed = self
                .glide
                .push(-amount, self.scroll_offset, self.max_scroll_offset());
            return PopupUpdate::from(changed);
        }

        self.glide.cancel();
        let next = (self.scroll_offset - amount).clamp(0.0, self.max_scroll_offset());
        PopupUpdate::from(self.scroll_rows_to(next))
    }

    /// Show the rows from `offset`, as the wheel or a glide frame moves them,
    /// and return whether they moved. Rows move under a pointer that may hold
    /// still, so its row is found again, and a submenu or help opened beside
    /// a row that moved closes. A glide does this on every frame it moves the
    /// rows, exactly as a notch that lands at once does.
    fn scroll_rows_to(&mut self, offset: f32) -> bool {
        if (offset - self.scroll_offset).abs() <= f32::EPSILON {
            return false;
        }

        self.scroll_offset = offset;
        self.close_child_popup();
        self.close_tooltip();

        if self.pointer.position().is_some() {
            self.keyboard_selection = None;
            self.refresh_pointer_target();
        }

        true
    }

    /// Open the submenu at `index` because the user chose it: by a click, a
    /// key or an assistive technology. A glide still moving the rows stops,
    /// because its next frame would close the submenu the user just entered,
    /// as moving rows close one that opened by hovering.
    fn enter_submenu(
        &mut self,
        index: usize,
        initial_selection: PopupMenuInitialSelection,
    ) -> bool {
        let opened = self.open_submenu(index, initial_selection);

        if opened {
            self.glide.cancel();
        }

        opened
    }

    /// Scroll so that the entry at `index` is entirely visible.
    fn scroll_into_view(&mut self, index: usize) {
        let Some(entry) = self.request.entries.get(index) else {
            return;
        };
        let top = self.entry_top(index);
        let bottom = top + menu_entry_height(entry, self.text_scale);
        let visible = self
            .rows_viewport(self.request.logical_width as f32)
            .height();

        // Revealing the selected row is an explicit move, also when it is
        // already visible: a glide must not carry it out of view afterwards,
        // and its next frame would hand the selection back to a still pointer.
        self.glide.cancel();
        self.scroll_offset = visible_document_offset(self.scroll_offset, top, bottom, visible)
            .clamp(0.0, self.max_scroll_offset());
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
        let previous = self.pointer.position();
        let previous_hover_detail = self
            .hovered_index
            .and_then(|index| previous.and_then(|point| self.hover_detail_at(index, point)));
        let hovered_index = self.hit_test(position);
        let next_hover_detail =
            hovered_index.and_then(|index| self.hover_detail_at(index, position));
        let changed = hovered_index != self.hovered_index
            || previous_hover_detail != next_hover_detail
            || self.keyboard_selection.is_some();
        self.hovered_index = hovered_index;

        self.pointer.update(
            position,
            self.target_for_row(hovered_index, next_hover_detail),
        );

        if hovered_index.is_some() {
            self.keyboard_selection = None;
        }

        let submenu_changed = self.sync_hover_submenu_at(
            Instant::now(),
            Some((previous.unwrap_or(position), position)),
        );
        let tooltip_changed = self.sync_tooltip();
        PopupUpdate::from(changed || submenu_changed || tooltip_changed)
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
                        .pointer
                        .position()
                        .and_then(|point| self.action_grid_button_at(index, point))
                        .map_or_else(PopupUpdate::none, |button| {
                            self.activate_action_grid_button(index, button)
                        });
                }

                if self.enter_submenu(index, PopupMenuInitialSelection::FirstSelectable) {
                    return PopupUpdate::redraw_popup();
                }

                let Some((id, enabled)) = self.entry_action(index) else {
                    return PopupUpdate::close();
                };

                if !enabled {
                    return PopupUpdate::none();
                }

                menu_action(id)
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
                    self.pointer
                        .position()
                        .and_then(|point| self.action_grid_button_at(index, point))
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
            // Selecting through the shared path also stops a glide, whose next
            // frame would otherwise hand the selection back to a still pointer
            // before Enter activates it.
            let changed =
                self.set_keyboard_selection(Some(KeyboardSelection::Toggle { index, side }));
            return PopupUpdate::from(changed || tooltip_changed);
        }

        let changed = match side {
            MenuToggleSide::Right => index.is_some_and(|index| {
                self.enter_submenu(index, PopupMenuInitialSelection::FirstSelectable)
            }),
            MenuToggleSide::Left if self.request.is_submenu() => return PopupUpdate::close(),
            MenuToggleSide::Left => self.close_child_popup(),
        };

        PopupUpdate::from(changed || tooltip_changed)
    }

    fn item_rect(&self, index: usize, width: f32) -> Rect {
        let top = MENU_PADDING + self.entry_top(index) - self.scroll_offset;
        Rect::from_xywh(
            0.0,
            top,
            width,
            menu_entry_height(&self.request.entries[index], self.text_scale),
        )
    }

    fn entry_top(&self, end_index: usize) -> f32 {
        self.request
            .entries
            .iter()
            .take(end_index)
            .map(|entry| menu_entry_height(entry, self.text_scale))
            .sum()
    }

    fn hit_test(&self, point: Point) -> Option<usize> {
        // Scrolled rows stop at the padding. Half-open bounds assign every
        // shared edge to the row or control painted below or to its right.
        if !self
            .rows_viewport(self.request.logical_width as f32)
            .contains(point)
        {
            return None;
        }

        // Walk the row offsets once, as painting does. Asking item_rect for
        // each row would sum every earlier row's height again, which makes a
        // pointer move over a long history menu quadratic in its length. The
        // running sum adds the same heights in the same order as entry_top,
        // so each row's rectangle is bit-identical to item_rect's.
        let width = self.request.logical_width as f32;
        let mut offset = 0.0;

        for (index, entry) in self.request.entries.iter().enumerate() {
            let height = menu_entry_height(entry, self.text_scale);
            let row = Rect::from_xywh(
                0.0,
                MENU_PADDING + offset - self.scroll_offset,
                width,
                height,
            );
            offset += height;

            match entry {
                PopupMenuEntry::Action { .. }
                | PopupMenuEntry::Submenu { .. }
                | PopupMenuEntry::ButtonGrid { .. }
                | PopupMenuEntry::Toggle { .. }
                    if row.contains(point) =>
                {
                    return Some(index);
                }

                // Row tops only increase, so once a row starts below the
                // pointer no later row can contain it. Its bottom edge is not
                // a safe bound: at fractional text scales a row's rounded
                // bottom can lie a hair below the next row's top, and stopping
                // there would miss the next row's own top edge.
                _ if point.y < row.top => return None,
                _ => {}
            }
        }

        None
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

    fn target_for_row(&self, row: Option<usize>, detail: Option<HoverDetail>) -> MenuTarget<usize> {
        MenuTarget::at(row, |index| match detail {
            Some(HoverDetail::Toggle(side)) => self.toggle_action(index, side),
            Some(HoverDetail::GridButton(button)) => self.grid_button_action(index, button),
            None => self
                .entry_action(index)
                .and_then(|(id, enabled)| enabled.then_some(id)),
        })
    }

    /// Scrolling or resizing can change what a stationary pointer will click.
    fn refresh_pointer_target(&mut self) {
        let Some(point) = self.pointer.position() else {
            return;
        };
        let row = self.hit_test(point);
        let detail = row.and_then(|index| self.hover_detail_at(index, point));
        self.pointer.update(point, self.target_for_row(row, detail));

        // Resizing or scrolling must not transfer focus from the keyboard.
        if self.keyboard_selection.is_none() {
            self.hovered_index = row;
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

        let scrolled = (self.scroll_offset - offset).abs() > f32::EPSILON;
        if scrolled {
            self.refresh_pointer_target();
        }

        changed || scrolled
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
        .position(|rect| rect.contains(point))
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

    fn grid_button_action(&self, index: usize, button_index: usize) -> Option<usize> {
        let PopupMenuEntry::ButtonGrid { buttons, .. } = self.request.entries.get(index)? else {
            return None;
        };
        let button = buttons.get(button_index)?;
        button.enabled.then_some(button.id)
    }

    fn activate_action_grid_button(&self, index: usize, button_index: usize) -> PopupUpdate {
        self.grid_button_action(index, button_index)
            .map_or_else(PopupUpdate::none, menu_action)
    }

    fn toggle_side_at(&self, index: usize, point: Point) -> Option<MenuToggleSide> {
        let PopupMenuEntry::Toggle { .. } = self.request.entries.get(index)? else {
            return None;
        };

        let toggle_rect =
            menu_control_rect(self.item_rect(index, self.request.logical_width as f32));

        if !toggle_rect.contains(point) {
            return None;
        }

        Some(if point.x < toggle_rect.center_x() {
            MenuToggleSide::Left
        } else {
            MenuToggleSide::Right
        })
    }

    fn toggle_action(&self, index: usize, side: MenuToggleSide) -> Option<usize> {
        let PopupMenuEntry::Toggle {
            left_id, right_id, ..
        } = self.request.entries.get(index)?
        else {
            return None;
        };

        Some(match side {
            MenuToggleSide::Left => *left_id,
            MenuToggleSide::Right => *right_id,
        })
    }

    fn activate_toggle(&self, index: usize, side: MenuToggleSide) -> PopupUpdate {
        self.toggle_action(index, side)
            .map_or_else(PopupUpdate::none, menu_action)
    }

    fn toggle_selected_side(&self, index: usize) -> Option<MenuToggleSide> {
        let PopupMenuEntry::Toggle { selected, .. } = self.request.entries.get(index)? else {
            return None;
        };

        Some(*selected)
    }
}

fn menu_action(id: usize) -> PopupUpdate {
    PopupUpdate::close_hierarchy_with_owner_redraw().with_result(PopupValue::Menu(id))
}

/// The monitor showing a menu, in physical screen pixels.
#[derive(Clone, Copy)]
struct ScreenBounds {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

/// How far a submenu overlaps the menu it opens from, in logical pixels, so
/// the two read as connected.
const SUBMENU_OVERLAP: f32 = 8.0;

/// How long another hovered row waits after the last movement inside the
/// safe triangle. A little over one 30 Hz pointer update interval lets a
/// diagonal move continue while keeping a deliberate row switch responsive.
const SUBMENU_AIM_TIMEOUT: Duration = Duration::from_millis(40);

/// The space between neighboring buttons of a button grid, horizontally and
/// vertically, in logical pixels, so that adjacent buttons read and hit test
/// as separate targets.
const GRID_BUTTON_GAP: f32 = 8.0;

/// The height of one row of grid buttons, in logical pixels. Unlike the
/// text rows' heights, it does not grow with the system text size.
const GRID_BUTTON_HEIGHT: f32 = 28.0;

/// The height of a section header row at the default text size, in logical
/// pixels. `TextScale::control_extent` grows it with larger text and never
/// shrinks it.
const HEADER_ROW_HEIGHT: f32 = 28.0;

/// The height of a two-way toggle row at the default text size, in logical
/// pixels: inside the control insets, the segmented control is then as tall
/// as an action row. Larger text grows the whole row through
/// `TextScale::control_extent` while the insets stay fixed, so the control
/// becomes slightly taller than a scaled action row.
const TOGGLE_ROW_HEIGHT: f32 = ACTION_ROW_HEIGHT + 2.0 * CONTROL_INSET_Y;

/// How far a row's control sits inside the row horizontally, in logical
/// pixels, near the inset of ordinary row labels (`LABEL_MARGIN`).
const CONTROL_INSET_X: f32 = 12.0;

/// How far a row's control sits inside the row vertically, in logical
/// pixels. It does not grow with the text size.
const CONTROL_INSET_Y: f32 = 4.0;

/// Extra trailing space in submenu rows accommodates the chevron.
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

/// The part of a row's width its label cannot use. Rendering subtracts it
/// from the row's width and submenu sizing adds it to the label's, so a
/// submenu sized for a label lays that label out on one line without cutting
/// it short.
fn label_inset(entry: &PopupMenuEntry, has_icons: bool) -> f32 {
    let trailing = if matches!(entry, PopupMenuEntry::Submenu { .. }) {
        SUBMENU_LABEL_TRAILING
    } else {
        LABEL_MARGIN
    };
    let indicator = if entry.dirty() {
        DIRTY_INDICATOR_WIDTH
    } else {
        0.0
    };

    label_x(has_icons) + trailing + indicator.max(1.0)
}

fn menu_entry_height(entry: &PopupMenuEntry, scale: TextScale) -> f32 {
    match entry {
        PopupMenuEntry::Action { .. } | PopupMenuEntry::Submenu { .. } => {
            scale.control_extent(ACTION_ROW_HEIGHT)
        }
        PopupMenuEntry::Header { .. } => scale.control_extent(HEADER_ROW_HEIGHT),
        // The buttons and the gaps between them, inside the row's control
        // insets (see menu_control_rect).
        PopupMenuEntry::ButtonGrid { columns, buttons } => {
            let rows = buttons.len().max(1).div_ceil((*columns).max(1));
            GRID_BUTTON_HEIGHT * rows as f32
                + GRID_BUTTON_GAP * rows.saturating_sub(1) as f32
                + 2.0 * CONTROL_INSET_Y
        }
        PopupMenuEntry::Toggle { .. } => scale.control_extent(TOGGLE_ROW_HEIGHT),
        PopupMenuEntry::Separator => SEPARATOR_HEIGHT,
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

/// The rectangles of a button grid's buttons, in button order.
///
/// This yields them lazily rather than collecting them. Hit testing runs on
/// every pointer move over a grid and only needs the first match, and
/// painting and accessibility pair each rectangle with its button, so none of
/// them needs a list of its own.
fn action_grid_button_rects(
    item_rect: Rect,
    columns: usize,
    buttons: &[PopupMenuButton],
) -> impl Iterator<Item = Rect> {
    let count = buttons.len();
    let grid_rect = menu_control_rect(item_rect);

    // Without buttons the range below is empty. Keep at least one column and
    // row anyway, so the unused sizes stay finite instead of dividing by zero.
    let columns = columns.clamp(1, count.max(1));
    let rows = count.div_ceil(columns).max(1);
    let button_width =
        ((grid_rect.width() - GRID_BUTTON_GAP * (columns - 1) as f32) / columns as f32).max(1.0);
    let button_height =
        ((grid_rect.height() - GRID_BUTTON_GAP * (rows - 1) as f32) / rows as f32).max(1.0);

    (0..count).map(move |index| {
        let row = index / columns;
        let column = index % columns;
        let left = grid_rect.left + column as f32 * (button_width + GRID_BUTTON_GAP);
        let top = grid_rect.top + row as f32 * (button_height + GRID_BUTTON_GAP);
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
}

/// The area a row's control (a toggle or a button grid) fills: the row less
/// `CONTROL_INSET_X` and `CONTROL_INSET_Y` on each side.
fn menu_control_rect(item_rect: Rect) -> Rect {
    Rect::from_xywh(
        item_rect.left + CONTROL_INSET_X,
        item_rect.top + CONTROL_INSET_Y,
        (item_rect.width() - 2.0 * CONTROL_INSET_X).max(1.0),
        (item_rect.height() - 2.0 * CONTROL_INSET_Y).max(1.0),
    )
}
