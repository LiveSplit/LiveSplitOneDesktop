//! Menu descendant-popup requests, tooltip measurement and submenu placement.
//!
//! Source identity tracks requested children; the runner executes the queued
//! requests and performs actual teardown. Menu geometry is logical while desktop
//! fallback positions and monitor bounds are physical pixels.

use crate::{
    FontContext, Window,
    appearance::theme,
    diagnostics,
    graphics::{Color, Point, Rect},
    host::window::anchor::PopupAnchor,
    popup::{
        PopupWindow,
        content::menu::{
            LABEL_FONT_SIZE, LABEL_MARGIN, MAX_SUBMENU_WIDTH, MENU_PADDING, MenuPopup, MenuTooltip,
            MenuTooltipTarget, OpenSubmenu, PendingTooltip, SUBMENU_AIM_TIMEOUT, SUBMENU_OVERLAP,
            SubmenuAim, label_inset,
            layout::{action_grid_button_rects, menu_entry_height},
            menu_height_limit, render,
        },
    },
    widgets::{
        PopupMenuEntry, PopupMenuInitialSelection, PopupMenuPopupRequest, TooltipPopupRequest,
        TooltipStyle, build_ellipsized_line,
        overlays::{
            source::PopupSourceId,
            tooltip::{geometry, label::Help},
        },
    },
};
use dpi::{LogicalPosition, PhysicalPosition, PhysicalSize};
use std::{mem, time::Instant};

#[cfg(test)]
mod tests;

impl MenuPopup {
    pub(crate) fn inherit_placement(&mut self, parent: &Self) {
        self.surface.monitor_bounds = parent.surface.monitor_bounds;
    }

    /// The row whose submenu is open.
    pub(crate) fn open_submenu_index(&self) -> Option<usize> {
        self.submenu.as_ref().map(|submenu| submenu.index)
    }

    /// The source the open submenu was requested as.
    pub(crate) fn submenu_source(&self) -> Option<&PopupSourceId> {
        self.submenu.as_ref().map(|submenu| &submenu.source_id)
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
        let aim = self.submenu.as_ref().and_then(|submenu| submenu.aim);

        if motion.is_none() && aim.is_none() {
            return false;
        }

        if let Some(submenu) = &mut self.submenu
            && self.hovered_index != Some(submenu.index)
        {
            match motion {
                Some((from, to)) => {
                    let origin = aim.map_or(from, |aim| aim.origin);

                    if submenu.heads_for(origin, to) {
                        submenu.aim = Some(SubmenuAim { origin, moved: now });
                        return false;
                    }
                }
                None if aim.is_some_and(|aim| now < aim.moved + SUBMENU_AIM_TIMEOUT) => {
                    return false;
                }
                None => {}
            }
        }

        if let Some(submenu) = &mut self.submenu {
            submenu.aim = None;
        }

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

        if self.open_submenu_index() == Some(index) {
            return false;
        }

        let Some(owner_window_id) = self.surface.window_id else {
            return false;
        };

        let source_id = PopupSourceId::new();
        let logical_width = self.measured_width(entries);
        // Include the child's top/bottom padding so its first row lines up
        // with this row when opening down, and its last row when flipped up.
        // Inset both horizontal edges for the usual overlap with the parent.
        let row = self
            .item_rect(index, self.logical_width as f32)
            .with_inset((SUBMENU_OVERLAP, -MENU_PADDING));
        let anchor = PopupAnchor::Beside(row);

        if let Err(error) = self.producer.request_menu_open(
            source_id.clone(),
            owner_window_id,
            PopupMenuPopupRequest {
                entries: entries.to_vec(),
                screen_position: anchor
                    .screen_position(self.surface.screen_position, self.surface.scale_factor),
                logical_width,
                max_logical_height: self.child_height_limit(),

                anchor,
                initial_selection,
            },
        ) {
            diagnostics::report(format_args!("Failed to request submenu: {error}"));
            return false;
        }

        // Where the submenu was asked to open, until its window says where
        // it did (see `child_opened`).
        let rect = Rect::from_xywh(
            row.right,
            row.top,
            logical_width as f32,
            self.child_logical_height(entries) as f32,
        );
        self.submenu = Some(OpenSubmenu::requested(index, source_id, rect));
        true
    }

    /// Learn where the submenu opened by `source` actually is, once its
    /// window `window` is shown. Backends flip and slide submenus that do
    /// not fit, so the requested place is not always where it ended up.
    /// A backend without desktop positions may instead expose the configured
    /// popup position relative to this parent (Wayland). Before configuration,
    /// the requested rectangle remains the best available estimate.
    pub(crate) fn child_opened(&mut self, source: &PopupSourceId, window: &Window) {
        let Some(submenu) = self
            .submenu
            .as_mut()
            .filter(|submenu| submenu.source_id.matches(source))
        else {
            return;
        };

        if let Some(position) = window.popup_parent_position() {
            submenu.rect =
                relative_child_bounds(position, window.surface_size(), window.scale_factor());
            return;
        }

        let (Some(child), Some(own)) = (
            window.known_surface_screen_position(),
            self.surface.known_screen_position,
        ) else {
            return;
        };

        submenu.rect = child_bounds(own, child, window.surface_size(), self.surface.scale_factor);
    }

    /// Forget a matching child without queuing a second close. Pointer aim is
    /// owned by that opening and must not survive Escape in the child.
    pub(crate) fn forget_child(&mut self) {
        self.submenu = None;
    }

    pub(crate) fn close_child_popup(&mut self) -> bool {
        let Some(submenu) = self.submenu.take() else {
            return false;
        };

        if let Err(error) = self.producer.request_popup_close(&submenu.source_id) {
            diagnostics::report(format_args!("Failed to request submenu close: {error}"));
        }

        true
    }

    /// Forget the requested tooltip once its window closed by itself or its
    /// opening was dismissed, without queuing a close.
    pub(crate) fn forget_tooltip(&mut self) {
        self.tooltip = MenuTooltip::Closed;
    }

    /// Close the open tooltip or cancel the waiting one. Returns whether a
    /// tooltip had been requested; its window may not exist yet. A waiting
    /// one was never requested.
    pub(crate) fn close_tooltip(&mut self) -> bool {
        let MenuTooltip::Open { source_id, .. } =
            mem::replace(&mut self.tooltip, MenuTooltip::Closed)
        else {
            return false;
        };

        if let Err(error) = self.producer.request_popup_close(&source_id) {
            diagnostics::report(format_args!(
                "Failed to request menu tooltip close: {error}"
            ));
        }

        true
    }

    pub(crate) fn sync_tooltip(&mut self) -> bool {
        self.sync_tooltip_at(Instant::now())
    }

    pub(crate) fn pending_tooltip_deadline(&self) -> Option<Instant> {
        let MenuTooltip::Pending(pending) = self.tooltip else {
            return None;
        };
        pending
            .delay
            .deadline(pending.started, self.producer.tooltip_delay())
    }

    pub(crate) fn sync_tooltip_at(&mut self, now: Instant) -> bool {
        let selected = self
            .tooltip_target()
            .filter(|&target| self.tooltip_text(target).is_some());

        let pending = match self.tooltip {
            MenuTooltip::Pending(pending) => Some(pending),
            _ if self.tooltip.open_target() == selected => return false,
            MenuTooltip::Closed | MenuTooltip::Open { .. } => None,
        };

        // Retain the hover instant while moving within one row. Like ordinary
        // widgets, menus use the supplied style's delay; only icon actions opt
        // into immediate identification. Measure the tooltip itself only when due.
        let pending = pending.filter(|pending| Some(pending.target) == selected);
        let changed = self.close_tooltip();
        let Some(target) = selected else {
            return changed;
        };

        let Some(window_id) = self.surface.window_id else {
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
            self.tooltip = MenuTooltip::Pending(pending);
            return changed;
        }

        let Some((source_id, request)) = self.tooltip_text(target).and_then(|help| {
            let mut text = String::new();
            help.write_to(&mut text);
            self.tooltip_request(target, text)
        }) else {
            return changed;
        };

        if let Err(error) = self.producer.request_popup_open(PopupWindow::tooltip(
            source_id.clone(),
            window_id,
            request,
        )) {
            diagnostics::report(format_args!("Failed to request menu tooltip: {error}"));
            return changed;
        }

        self.tooltip = MenuTooltip::Open { target, source_id };
        true
    }

    fn tooltip_target(&self) -> Option<MenuTooltipTarget> {
        let index = self.selected_entry()?;
        let button = if self.hovered_index.is_some() {
            self.pointer
                .position()
                .and_then(|point| self.action_grid_button_at(index, point))
        } else {
            self.keyboard_grid_button(index)
        };
        Some(match button {
            Some(button) => MenuTooltipTarget::GridButton(index, button),
            None => MenuTooltipTarget::Entry(index),
        })
    }

    // Only the target survives across the hover delay. Borrow the actual
    // description from the captured menu until a tooltip window needs a copy.
    fn tooltip_text(&self, target: MenuTooltipTarget) -> Option<Help<'_>> {
        match target {
            MenuTooltipTarget::Entry(index) => {
                let entry = self.rows.entry(index)?;
                let (PopupMenuEntry::Action { label, .. } | PopupMenuEntry::Submenu { label, .. }) =
                    entry
                else {
                    return None;
                };
                // Keyboard selection can precede the first paint of a row.
                // In that case use the same layout the row will paint.
                let clipped = self.paint.clipped_caption(index).unwrap_or_else(|| {
                    let width = self.paint.width().unwrap_or(self.logical_width as f32);
                    let available = width - label_inset(entry, self.rows.has_icons());
                    self.fonts.as_ref().is_some_and(|fonts| {
                        render::entry_line(
                            fonts,
                            label,
                            Color::WHITE,
                            available,
                            self.text_scale.apply(LABEL_FONT_SIZE),
                        )
                        .is_truncated()
                    })
                });
                let caption = clipped.then_some(label.as_ref());
                let description = entry.tooltip();
                (caption.is_some() || description.is_some())
                    .then(|| Help::new(caption, description.unwrap_or_default()))
            }
            MenuTooltipTarget::GridButton(index, button) => {
                let PopupMenuEntry::ButtonGrid { buttons, .. } = self.rows.entry(index)? else {
                    return None;
                };
                let button = buttons.get(button)?;
                button
                    .tooltip
                    .filter(|text| button.enabled && !text.is_empty())
                    .map(|text| Help::new(None, text))
            }
        }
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
        tooltip: impl Into<String>,
    ) -> Option<(PopupSourceId, TooltipPopupRequest)> {
        let target_rect = match target {
            MenuTooltipTarget::Entry(entry_index) => {
                self.item_rect(entry_index, self.logical_width as f32)
            }
            MenuTooltipTarget::GridButton(entry_index, button_index) => {
                let PopupMenuEntry::ButtonGrid { columns, buttons } =
                    self.rows.entry(entry_index)?
                else {
                    return None;
                };

                action_grid_button_rects(
                    self.item_rect(entry_index, self.logical_width as f32),
                    *columns,
                    buttons,
                )
                .nth(button_index)?
            }
        };

        let style = self.tooltip_style(target);
        let tooltip = tooltip.into();
        let size = geometry::measure(self.fonts.as_ref()?, &tooltip, &style);

        Some((
            PopupSourceId::new(),
            TooltipPopupRequest::new(
                tooltip,
                style,
                target_rect,
                size,
                self.surface.screen_position,
                self.surface.scale_factor,
            ),
        ))
    }

    /// Fit a root or submenu to its longest entry, up to the monitor's
    /// available width and the readable line length at this text size.
    /// Without font resources the caller's requested width is used.
    pub(crate) fn measured_width(&self, entries: &[PopupMenuEntry]) -> f64 {
        let Some(fonts) = &self.fonts else {
            return self.logical_width;
        };

        let has_icons = entries.iter().any(|entry| entry.icon().is_some());
        let widest = entries
            .iter()
            .filter_map(|entry| match entry {
                PopupMenuEntry::Action { label, .. } | PopupMenuEntry::Submenu { label, .. } => {
                    Some(
                        label_width(fonts, label, self.text_scale.apply(LABEL_FONT_SIZE))
                            + label_inset(entry, has_icons),
                    )
                }
                // Headers are centered with a margin on either side.
                PopupMenuEntry::Header { label } => Some(
                    label_width(
                        fonts,
                        label,
                        self.text_scale.apply(theme::FONT_SIZE_CONTROL),
                    ) + 2.0 * LABEL_MARGIN,
                ),
                PopupMenuEntry::Toggle {
                    left_label,
                    right_label,
                    ..
                } => {
                    let font_size = self.text_scale.apply(LABEL_FONT_SIZE);
                    let label = label_width(fonts, left_label, font_size).max(label_width(
                        fonts,
                        right_label,
                        font_size,
                    ));
                    // Two equal segments, each with a 6px label inset, and
                    // the outer control has 12px of space on either side.
                    Some(2.0 * (label + 12.0) + 24.0)
                }
                PopupMenuEntry::ButtonGrid { .. } | PopupMenuEntry::Separator => None,
            })
            .fold(0.0, f32::max);

        let preferred_limit = f64::from(self.text_scale.control_extent(MAX_SUBMENU_WIDTH as f32))
            .max(self.logical_width);
        let limit = self
            .surface
            .monitor_bounds
            .map_or(preferred_limit, |bounds| {
                preferred_limit
                    .min(f64::from(bounds.right - bounds.left) / self.surface.scale_factor)
            });

        // At the default size a submenu retains its parent's width. Enlarged
        // menus must also fit when a high-DPI monitor has few logical pixels.
        let width = f64::from(widest.ceil()).min(limit).max(self.logical_width);
        if !self.text_scale.is_enlarged() {
            width
        } else {
            width.min(limit)
        }
    }

    /// How tall a submenu of `entries` is: a child taller than it may be
    /// scrolls within its limit.
    fn child_logical_height(&self, entries: &[PopupMenuEntry]) -> f64 {
        let content = f64::from(
            MENU_PADDING
                + entries
                    .iter()
                    .map(|entry| menu_entry_height(entry, self.text_scale))
                    .sum::<f32>()
                + MENU_PADDING,
        );
        self.child_height_limit()
            .map_or(content, |limit| content.min(limit))
    }

    /// The tallest a submenu may be: limited by the monitor this menu is on,
    /// where its submenus open, or else by this menu's own limit.
    fn child_height_limit(&self) -> Option<f64> {
        self.surface
            .monitor_bounds
            .map(|bounds| {
                menu_height_limit(
                    (bounds.bottom - bounds.top) as u32,
                    self.surface.scale_factor,
                )
            })
            .or(self.max_logical_height)
    }
}

/// How far behind the pointer the safe triangle starts, in logical pixels;
/// see `OpenSubmenu::heads_for`. Just enough for one-pixel steps: a larger
/// head start widens the triangle near the pointer, and a move straight down
/// the menu would keep the submenu for a row or more.
const AIM_SLACK: f32 = 2.0;

impl OpenSubmenu {
    /// A submenu just requested at `rect`, without pointer aim: aim belongs
    /// to the submenu it heads for, and a click on another submenu row can
    /// replace that submenu mid-aim.
    pub(crate) fn requested(index: usize, source_id: PopupSourceId, rect: Rect) -> Self {
        Self {
            index,
            source_id,
            rect,
            aim: None,
        }
    }

    /// Whether a pointer that left the submenu's row at `origin`, now at
    /// `to`, heads for this submenu, on whichever side it opened: it lies in
    /// the triangle from just behind `origin` to the submenu's edge facing
    /// it, so the steepest path that counts is the one to the submenu's far
    /// corner, however tall the submenu is. The corner sits `AIM_SLACK`
    /// behind, away from the submenu, because a triangle with its corner at
    /// the pointer has no width there, and the first one-pixel step of a
    /// slow diagonal, straight down, would leave it.
    fn heads_for(&self, origin: Point, to: Point) -> bool {
        let child = self.rect;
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
}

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
fn label_width(fonts: &FontContext, label: &str, font_size: f32) -> f32 {
    // Wide enough that no label is cut short; only the line's width is read.
    const UNCONSTRAINED: f32 = 100_000.0;

    build_ellipsized_line(
        fonts,
        label,
        font_size,
        theme::FONT_FAMILIES,
        Color::WHITE,
        UNCONSTRAINED,
    )
    .longest_line()
}
