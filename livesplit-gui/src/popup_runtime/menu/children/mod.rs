//! Menu descendant-popup requests, tooltip measurement and submenu placement.
//!
//! Source identity tracks requested children; the runner executes the queued
//! requests and performs actual teardown. Menu geometry is logical while desktop
//! fallback positions and monitor bounds are physical pixels.

use crate::{
    diagnostics,
    popup_runtime::{
        PopupSourceId, PopupWindow,
        menu::{
            MenuPopup, MenuTooltipTarget, PendingTooltip, action_grid_button_rects,
            menu_entry_height,
        },
    },
    widgets::{
        PopupMenuEntry, PopupMenuInitialSelection, PopupMenuPopupRequest, TooltipPopupRequest,
        TooltipStyle,
        tooltip::geometry::{self, Geometry},
    },
};
use skia_safe::Point;
use std::time::Instant;
use winit::dpi::PhysicalPosition;

#[cfg(test)]
mod tests;

impl MenuPopup {
    pub(crate) fn sync_hover_submenu(&mut self) -> bool {
        // Hover opens children immediately. Keyboard selection deliberately
        // stays in the current menu until explicit Right/Enter activation.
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

        if let Err(error) = self.producer.request_menu_open(
            source_id.clone(),
            owner_window_id,
            PopupMenuPopupRequest {
                entries: entries.to_vec(),
                logical_position: Point::new(
                    self.request.logical_width as f32 - 8.0,
                    self.item_rect(index, self.request.logical_width as f32)
                        .top
                        .round()
                        - 6.0,
                ),
                screen_position: self.submenu_screen_position(index, entries),
                logical_width: self.request.logical_width,
                native_owner: self.request.native_owner,
                is_submenu: true,
                initial_selection,
            },
        ) {
            diagnostics::report(format_args!("Failed to request submenu: {error}"));
            return false;
        }

        self.open_submenu_index = Some(index);
        self.child_source_id = Some(source_id);
        true
    }

    pub(crate) fn close_child_popup(&mut self) -> bool {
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
            TooltipPopupRequest::new(
                tooltip.to_owned(),
                style,
                geometry,
                self.request.native_owner,
            ),
        ))
    }

    fn submenu_screen_position(
        &self,
        index: usize,
        entries: &[PopupMenuEntry],
    ) -> PhysicalPosition<i32> {
        // Popup window positions are physical screen coordinates, but menu geometry is
        // laid out in logical units. Convert the submenu offsets into physical pixels
        // here so submenu placement stays aligned on HiDPI screens.
        let scale_factor = self.scale_factor;
        let overlap = (8.0 * scale_factor).round() as i32;
        let row_top = (self.item_rect(index, self.request.logical_width as f32).top as f64
            * scale_factor)
            .round() as i32;
        let child_height = ((6.0 + entries.iter().map(menu_entry_height).sum::<f32>() + 6.0) as f64
            * scale_factor)
            .round() as i32;
        let width = (self.request.logical_width * scale_factor).round() as i32;
        let parent_left = self.screen_position.x;
        let parent_right = parent_left + width;
        let mut x = parent_right - overlap;
        let mut y = self.screen_position.y + row_top - (6.0 * scale_factor).round() as i32;

        if let Some(bounds) = self.monitor_bounds {
            if x + width > bounds.right {
                x = parent_left - width + overlap;
            }

            y = y.clamp(bounds.top, (bounds.bottom - child_height).max(bounds.top));
        }

        PhysicalPosition::new(x, y)
    }
}
