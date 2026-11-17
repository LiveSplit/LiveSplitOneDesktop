//! Menu descendant-popup requests, tooltip measurement and submenu placement.
//!
//! Source identity tracks requested children; the runner executes the queued
//! requests and performs actual teardown. Menu geometry is logical while desktop
//! fallback positions and monitor bounds are physical pixels.

use crate::{
    FontContext, Window, diagnostics,
    graphics::{Color, Point, Rect},
    platform::windowing::PopupAnchor,
    popup_runtime::{
        PopupSourceId, PopupWindow,
        menu::{
            LABEL_FONT_SIZE, LABEL_X, MAX_SUBMENU_WIDTH, MENU_PADDING, MenuPopup,
            MenuTooltipTarget, PendingTooltip, SUBMENU_AIM_TIMEOUT, SUBMENU_OVERLAP, SubmenuAim,
            action_grid_button_rects, label_inset, menu_entry_height, menu_height_limit,
        },
    },
    theme,
    widgets::{
        PopupMenuEntry, PopupMenuInitialSelection, PopupMenuPopupRequest, TooltipPopupRequest,
        TooltipStyle, build_ellipsized_line,
        tooltip::geometry::{self, Geometry},
    },
};
use dpi::{LogicalPosition, PhysicalPosition, PhysicalSize};
use std::time::Instant;

#[cfg(test)]
mod tests;

impl MenuPopup {
    pub(crate) fn inherit_placement(&mut self, parent: &Self) {
        self.monitor_bounds = parent.monitor_bounds;
    }

    /// Open, replace or close the submenu for the hovered row at `now`,
    /// after the pointer moved by `motion` (from, to), or on a timer without.
    ///
    /// Hover opens a submenu immediately. The way to an open submenu often
    /// crosses other rows of this menu, diagonally toward one of its lower
    /// rows, so a pointer leaving the submenu's row keeps the submenu while it
    /// stays inside the triangle between where it left that row and the
    /// submenu's near edge, the "safe triangle" of desktop menus. The corner
    /// stays where the pointer left, rather than following each move, so
    /// pixel-sized steps of a diagonal move cannot fall out of it. Any other
    /// move switches at once, so moving along the menu is never delayed. A
    /// pointer that stops inside the triangle lets its row take over after
    /// `SUBMENU_AIM_TIMEOUT`, and one that reaches the submenu keeps it (see
    /// `handle_cursor_left`).
    /// Keyboard selection deliberately stays in the current menu until
    /// explicit Right/Enter activation, and clicks act at once.
    pub(crate) fn sync_hover_submenu_at(
        &mut self,
        now: Instant,
        motion: Option<(Point, Point)>,
    ) -> bool {
        // A timer may have been queued before a child closed. Only an armed
        // pointer transition may switch rows without fresh pointer movement.
        if motion.is_none() && self.submenu_aim.is_none() {
            return false;
        }

        if self.child_source_id.is_some()
            && self.open_submenu_index.is_some()
            && self.hovered_index != self.open_submenu_index
        {
            match motion {
                Some((from, to)) => {
                    let origin = self.submenu_aim.map_or(from, |aim| aim.origin);

                    if self.heads_for_child(origin, to) {
                        self.submenu_aim = Some(SubmenuAim { origin, moved: now });
                        return false;
                    }
                }
                None if self
                    .submenu_aim
                    .is_some_and(|aim| now < aim.moved + SUBMENU_AIM_TIMEOUT) =>
                {
                    return false;
                }
                None => {}
            }
        }

        self.submenu_aim = None;

        let Some(index) = self.hovered_index else {
            return self.close_child_popup();
        };

        match self.submenu_entries(index) {
            Some((_, true)) => self.open_submenu(index, PopupMenuInitialSelection::None),
            Some((_, false)) | None => self.close_child_popup(),
        }
    }

    pub(crate) fn open_submenu(
        &mut self,
        index: usize,
        initial_selection: PopupMenuInitialSelection,
    ) -> bool {
        let Some((entries, enabled)) = self.submenu_entries(index) else {
            return false;
        };

        if !enabled {
            return false;
        }

        if self.open_submenu_index == Some(index) && self.child_source_id.is_some() {
            return false;
        }

        let Some(owner_window_id) = self.window_id else {
            return false;
        };

        let source_id = PopupSourceId::new();
        let logical_width = self.submenu_width(entries);
        let requested = Point::new(
            self.request.logical_width as f32 - SUBMENU_OVERLAP,
            self.item_rect(index, self.request.logical_width as f32)
                .top
                .round()
                - 6.0,
        );

        if let Err(error) = self.producer.request_menu_open(
            source_id.clone(),
            owner_window_id,
            PopupMenuPopupRequest {
                entries: entries.to_vec(),
                logical_position: requested,
                screen_position: self.submenu_screen_position(index, entries, logical_width),
                logical_width,
                max_logical_height: self.child_height_limit(),
                is_submenu: true,
                // The child overlaps this menu by `SUBMENU_OVERLAP` on the
                // right; flipped, it overlaps it as much on the left.
                anchor: PopupAnchor::After {
                    span: self.request.logical_width - 2.0 * f64::from(SUBMENU_OVERLAP),
                },
                initial_selection,
            },
        ) {
            diagnostics::report(format_args!("Failed to request submenu: {error}"));
            return false;
        }

        // Where the submenu was asked to open, until its window says where
        // it did (see `child_opened`).
        self.child_rect = Some(Rect::from_xywh(
            requested.x,
            requested.y,
            logical_width as f32,
            self.child_logical_height(entries) as f32,
        ));
        self.open_submenu_index = Some(index);
        self.child_source_id = Some(source_id);
        true
    }

    /// Whether a pointer that left the submenu's row at `origin`, now at
    /// `to`, heads for the open submenu, on whichever side it opened: it lies
    /// in the triangle from just behind `origin` to the submenu's edge facing
    /// it, so the steepest path that counts is the one to the submenu's far
    /// corner, however tall the submenu is. The corner sits `AIM_SLACK`
    /// behind, away from the submenu, because a triangle with its corner at
    /// the pointer has no width there, and the first one-pixel step of a
    /// slow diagonal, straight down, would leave it.
    fn heads_for_child(&self, origin: Point, to: Point) -> bool {
        let Some(child) = self.child_rect else {
            return false;
        };
        let (edge, toward) = if child.left >= origin.x {
            (child.left, 1.0)
        } else {
            (child.right, -1.0)
        };
        triangle_contains(
            [
                Point::new(origin.x - toward * AIM_SLACK, origin.y),
                Point::new(edge, child.top),
                Point::new(edge, child.bottom),
            ],
            to,
        )
    }

    /// Learn where the submenu opened by `source` actually is, once its
    /// window `window` is shown. Backends flip and slide submenus that do
    /// not fit, so the requested place is not always where it ended up.
    /// A backend without desktop positions may instead expose the configured
    /// popup position relative to this parent (Wayland). Before configuration,
    /// the requested rectangle remains the best available estimate.
    pub(crate) fn child_opened(&mut self, source: &PopupSourceId, window: &Window) {
        if !self
            .child_source_id
            .as_ref()
            .is_some_and(|id| id.matches(source))
        {
            return;
        }

        if let Some(position) = window.popup_parent_position() {
            self.child_rect = Some(relative_child_bounds(
                position,
                window.surface_size(),
                window.scale_factor(),
            ));
            return;
        }

        let (Some(child), Some(own)) = (
            window.known_surface_screen_position(),
            self.known_screen_position,
        ) else {
            return;
        };

        self.child_rect = Some(child_bounds(
            own,
            child,
            window.surface_size(),
            self.scale_factor,
        ));
    }

    /// Forget a matching child without queuing a second close. Pointer aim is
    /// owned by that opening and must not survive Escape in the child.
    pub(crate) fn forget_child(&mut self) {
        self.child_source_id = None;
        self.open_submenu_index = None;
        self.submenu_aim = None;
        self.child_rect = None;
    }

    pub(crate) fn close_child_popup(&mut self) -> bool {
        self.submenu_aim = None;
        self.child_rect = None;

        let Some(source_id) = self.child_source_id.take() else {
            self.open_submenu_index = None;
            return false;
        };

        self.open_submenu_index = None;

        if let Err(error) = self.producer.request_popup_close(&source_id) {
            diagnostics::report(format_args!("Failed to request submenu close: {error}"));
        }

        true
    }

    pub(crate) fn close_tooltip(&mut self) -> bool {
        self.pending_tooltip = None;
        let changed = self.tooltip_source_id.is_some() || self.open_tooltip_target.is_some();

        if let Some(source_id) = self.tooltip_source_id.take()
            && let Err(error) = self.producer.request_popup_close(&source_id)
        {
            diagnostics::report(format_args!(
                "Failed to request menu tooltip close: {error}"
            ));
        }

        self.open_tooltip_target = None;
        changed
    }

    pub(crate) fn sync_tooltip(&mut self) -> bool {
        self.sync_tooltip_at(Instant::now())
    }

    pub(crate) fn pending_tooltip_deadline(&self) -> Option<Instant> {
        let pending = self.pending_tooltip?;
        pending
            .delay
            .deadline(pending.started, self.producer.tooltip_delay())
    }

    pub(crate) fn sync_tooltip_at(&mut self, now: Instant) -> bool {
        let hovered = self.target_tooltip();

        if self.pending_tooltip.is_none()
            && hovered.as_ref().map(|(target, _)| *target) == self.open_tooltip_target
        {
            return false;
        }

        // Retain the hover instant while moving within one row. Like ordinary
        // widgets, menus use the supplied style's delay; only icon actions opt
        // into immediate identification. Do not shape text until it is due.
        let pending = self.pending_tooltip.filter(|pending| {
            hovered
                .as_ref()
                .is_some_and(|(next, _)| pending.target == *next)
        });
        let changed = self.close_tooltip();
        let Some((target, tooltip)) = hovered else {
            return changed;
        };

        let Some(window_id) = self.window_id else {
            return changed;
        };

        if self.fonts.is_none() {
            return changed;
        }

        let pending = pending.unwrap_or_else(|| PendingTooltip {
            target,
            started: now,
            delay: self.tooltip_style(target).delay,
        });
        let Some(deadline) = pending
            .delay
            .deadline(pending.started, self.producer.tooltip_delay())
        else {
            return changed;
        };

        if now < deadline {
            self.pending_tooltip = Some(pending);
            return changed;
        }

        let Some(source_id_and_request) = self.tooltip_request(target, tooltip) else {
            return changed;
        };

        let (source_id, request) = source_id_and_request;

        if let Err(error) = self.producer.request_popup_open(PopupWindow::tooltip(
            source_id.clone(),
            window_id,
            request,
        )) {
            diagnostics::report(format_args!("Failed to request menu tooltip: {error}"));
            return changed;
        }

        self.tooltip_source_id = Some(source_id);
        self.open_tooltip_target = Some(target);
        true
    }

    fn target_tooltip(&self) -> Option<(MenuTooltipTarget, &'static str)> {
        let entry_index = self.selected_entry()?;
        let button_index = if self.hovered_index.is_some() {
            self.action_grid_button_at(entry_index, self.cursor_position)
        } else {
            self.keyboard_grid_button(entry_index)
        };

        if let Some(button_index) = button_index {
            let PopupMenuEntry::ButtonGrid { buttons, .. } =
                self.request.entries.get(entry_index)?
            else {
                return None;
            };

            let button = buttons.get(button_index)?;

            if !button.enabled {
                return None;
            }

            let tooltip = button.tooltip.filter(|text| !text.is_empty())?;
            return Some((
                MenuTooltipTarget::GridButton(entry_index, button_index),
                tooltip,
            ));
        }

        // Ordinary menu-row tooltips retain pointer-only behavior. Icon grids
        // additionally label the focused button so keyboard users need not guess.
        self.hovered_index?;

        let tooltip = match self.request.entries.get(entry_index)? {
            PopupMenuEntry::Action { tooltip, .. } | PopupMenuEntry::Submenu { tooltip, .. } => {
                *tooltip
            }

            PopupMenuEntry::Header { .. }
            | PopupMenuEntry::Toggle { .. }
            | PopupMenuEntry::ButtonGrid { .. }
            | PopupMenuEntry::Separator => None,
        }?;
        (!tooltip.is_empty()).then_some((MenuTooltipTarget::Entry(entry_index), tooltip))
    }

    fn tooltip_style(&self, target: MenuTooltipTarget) -> TooltipStyle {
        let style = self.appearance.get().tooltip_style();

        match target {
            MenuTooltipTarget::Entry(_) => style,
            MenuTooltipTarget::GridButton(_, _) => style.for_icon(),
        }
    }

    fn tooltip_request(
        &self,
        target: MenuTooltipTarget,
        tooltip: &'static str,
    ) -> Option<(PopupSourceId, TooltipPopupRequest)> {
        let target_rect = match target {
            MenuTooltipTarget::Entry(entry_index) => {
                self.item_rect(entry_index, self.request.logical_width as f32)
            }
            MenuTooltipTarget::GridButton(entry_index, button_index) => {
                let PopupMenuEntry::ButtonGrid { columns, buttons } =
                    self.request.entries.get(entry_index)?
                else {
                    return None;
                };

                action_grid_button_rects(
                    self.item_rect(entry_index, self.request.logical_width as f32),
                    *columns,
                    buttons,
                )
                .get(button_index)
                .copied()?
            }
        };

        let style = self.tooltip_style(target);
        let size = geometry::measure(self.fonts.as_ref()?, tooltip, &style);

        let geometry = Geometry::below(
            target_rect,
            size,
            &style,
            self.screen_position,
            self.scale_factor,
        );

        Some((
            PopupSourceId::new(),
            TooltipPopupRequest::new(tooltip.to_owned(), style, geometry),
        ))
    }

    /// A submenu is at least as wide as this menu, so stacked menus line up,
    /// and wider where a label needs it, as native menus size to their widest
    /// item, up to `MAX_SUBMENU_WIDTH` or the monitor's width if that is less:
    /// the backends keep a popup's size when placing it, so a wider one would
    /// end off-screen with its labels' ends and submenu arrows. Without fonts
    /// nothing can be measured, so it keeps this menu's width and long labels
    /// end in an ellipsis.
    fn submenu_width(&self, entries: &[PopupMenuEntry]) -> f64 {
        let Some(fonts) = &self.fonts else {
            return self.request.logical_width;
        };

        let has_icons = entries.iter().any(|entry| entry.icon().is_some());
        let widest = entries
            .iter()
            .filter_map(|entry| match entry {
                PopupMenuEntry::Action { label, .. } | PopupMenuEntry::Submenu { label, .. } => {
                    Some(label_width(fonts, label) + label_inset(entry, has_icons))
                }
                // Headers are centered with a margin on either side.
                PopupMenuEntry::Header { label } => Some(label_width(fonts, label) + 2.0 * LABEL_X),
                PopupMenuEntry::ButtonGrid { .. }
                | PopupMenuEntry::Toggle { .. }
                | PopupMenuEntry::Separator => None,
            })
            .fold(0.0, f32::max);

        let limit = self.monitor_bounds.map_or(MAX_SUBMENU_WIDTH, |bounds| {
            MAX_SUBMENU_WIDTH.min(f64::from(bounds.right - bounds.left) / self.scale_factor)
        });

        // Round up so subpixel widths cannot cut the widest label short.
        f64::from(widest.ceil()).clamp(
            self.request.logical_width,
            limit.max(self.request.logical_width),
        )
    }

    /// How tall a submenu of `entries` is: a child taller than it may be
    /// scrolls within its limit.
    fn child_logical_height(&self, entries: &[PopupMenuEntry]) -> f64 {
        let content = f64::from(
            MENU_PADDING + entries.iter().map(menu_entry_height).sum::<f32>() + MENU_PADDING,
        );
        self.child_height_limit()
            .map_or(content, |limit| content.min(limit))
    }

    /// The tallest a submenu may be: limited by the monitor this menu is on,
    /// where its submenus open, or else by this menu's own limit.
    fn child_height_limit(&self) -> Option<f64> {
        self.monitor_bounds
            .map(|bounds| menu_height_limit((bounds.bottom - bounds.top) as u32, self.scale_factor))
            .or(self.request.max_logical_height)
    }

    fn submenu_screen_position(
        &self,
        index: usize,
        entries: &[PopupMenuEntry],
        child_logical_width: f64,
    ) -> PhysicalPosition<i32> {
        // Popup window positions are physical screen coordinates, but menu geometry is
        // laid out in logical units. Convert the submenu offsets into physical pixels
        // here so submenu placement stays aligned on HiDPI screens.
        let scale_factor = self.scale_factor;
        let overlap = (f64::from(SUBMENU_OVERLAP) * scale_factor).round() as i32;
        let row_top = (self.item_rect(index, self.request.logical_width as f32).top as f64
            * scale_factor)
            .round() as i32;
        let child_height = (self.child_logical_height(entries) * scale_factor).round() as i32;
        let width = (self.request.logical_width * scale_factor).round() as i32;
        let child_width = (child_logical_width * scale_factor).round() as i32;
        let parent_left = self.screen_position.x;
        let parent_right = parent_left + width;
        let right = parent_right - overlap;
        let left = parent_left - child_width + overlap;
        let mut x = right;
        let mut y = self.screen_position.y + row_top - (6.0 * scale_factor).round() as i32;

        // A wider child can overflow where one of the parent's width would
        // not, so the flip decision uses the child's own width. X11 places
        // override-redirect popups exactly where asked, so a child that fits
        // on neither side opens on the roomier one and slides back onto the
        // monitor, over its parent if it has to, rather than off its edge.
        if let Some(bounds) = self.monitor_bounds {
            if right + child_width > bounds.right {
                let room_left = parent_left + overlap - bounds.left;
                let room_right = bounds.right - right;
                x = if left >= bounds.left || room_left > room_right {
                    left
                } else {
                    right
                };
                x = x.clamp(bounds.left, (bounds.right - child_width).max(bounds.left));
            }

            y = y.clamp(bounds.top, (bounds.bottom - child_height).max(bounds.top));
        }

        PhysicalPosition::new(x, y)
    }
}

/// How far behind the pointer the safe triangle starts, in logical pixels;
/// see `heads_for_child`. Just enough for one-pixel steps: a larger head
/// start widens the triangle near the pointer, and a move straight down the
/// menu would keep the submenu for a row or more.
const AIM_SLACK: f32 = 2.0;

/// Protocol-relative positions are already in parent logical units. Unlike
/// desktop geometry they have no physical desktop scale to divide out; the
/// child's buffer size converts using its own surface's scale.
fn relative_child_bounds(
    position: LogicalPosition<f64>,
    size: PhysicalSize<u32>,
    scale: f64,
) -> Rect {
    let size = size.to_logical::<f64>(scale);
    Rect::from_xywh(
        position.x as f32,
        position.y as f32,
        size.width as f32,
        size.height as f32,
    )
}

/// Every component is measured in the parent's logical pixels. Using the
/// child's scale for its size would shrink or enlarge the safe triangle on a
/// mixed-DPI boundary even though its screen coordinates remained correct.
fn child_bounds(
    own: PhysicalPosition<i32>,
    child: PhysicalPosition<i32>,
    size: PhysicalSize<u32>,
    parent_scale: f64,
) -> Rect {
    let scale = parent_scale as f32;
    Rect::from_xywh(
        (child.x - own.x) as f32 / scale,
        (child.y - own.y) as f32 / scale,
        size.width as f32 / scale,
        size.height as f32 / scale,
    )
}

/// Whether `point` lies in the triangle with `corners`, its edges included.
/// The cross products of each edge with the point have the same sign, or
/// are zero, exactly for points inside.
fn triangle_contains(corners: [Point; 3], point: Point) -> bool {
    let side = |a: Point, b: Point| (b.x - a.x) * (point.y - a.y) - (b.y - a.y) * (point.x - a.x);
    let [a, b, c] = corners;
    // A flipped submenu can put all three corners on the same vertical line.
    // The sign test alone accepts that entire infinite line as an interior.
    if (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x) == 0.0 {
        return false;
    }

    let sides = [side(a, b), side(b, c), side(c, a)];
    sides.iter().all(|&side| side >= 0.0) || sides.iter().all(|&side| side <= 0.0)
}

/// A label's width on one line, shaped as rendering shapes it.
fn label_width(fonts: &FontContext, label: &str) -> f32 {
    // Wide enough that no label is cut short; only the line's width is read.
    const UNCONSTRAINED: f32 = 100_000.0;

    build_ellipsized_line(
        fonts,
        label,
        LABEL_FONT_SIZE,
        theme::FONT_FAMILIES,
        Color::WHITE,
        UNCONSTRAINED,
    )
    .longest_line()
}
