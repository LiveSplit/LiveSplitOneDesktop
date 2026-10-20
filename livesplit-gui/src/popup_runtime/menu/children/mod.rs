//! Menu descendant-popup requests, tooltip measurement and submenu placement.
//!
//! Source identity tracks requested children; the runner executes the queued
//! requests and performs actual teardown. Menu geometry is logical while desktop
//! fallback positions and monitor bounds are physical pixels.

use crate::{
    popup_runtime::{
        PopupSourceId, PopupWindow,
        drawing::build_paragraph,
        menu::{MenuPopup, MenuTooltipTarget, action_grid_button_rects, menu_entry_height},
    },
    widgets::{
        PopupMenuEntry, PopupMenuInitialSelection, PopupMenuPopupRequest, TooltipPopupRequest,
    },
};
use skia_safe::Point;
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
            eprintln!("Failed to request submenu: {error}");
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
            eprintln!("Failed to request submenu close: {error}");
        }
        true
    }

    pub(crate) fn close_tooltip(&mut self) -> bool {
        let changed = self.tooltip_source_id.is_some() || self.open_tooltip_target.is_some();

        if let Some(source_id) = self.tooltip_source_id.take()
            && let Err(error) = self.producer.request_popup_close(&source_id)
        {
            eprintln!("Failed to request menu tooltip close: {error}");
        }

        self.open_tooltip_target = None;
        changed
    }

    pub(crate) fn sync_tooltip(&mut self) -> bool {
        let hovered = self.target_tooltip();

        if hovered.as_ref().map(|(target, _)| *target) == self.open_tooltip_target {
            return false;
        }

        let mut changed = self.close_tooltip();
        let Some((target, tooltip)) = hovered else {
            return changed;
        };

        let Some(window_id) = self.window_id else {
            return changed;
        };

        let Some(source_id_and_request) = self.tooltip_request(target, tooltip) else {
            return changed;
        };

        let (source_id, request) = source_id_and_request;

        if let Err(error) = self.producer.request_popup_open(PopupWindow::tooltip(
            source_id.clone(),
            window_id,
            request,
        )) {
            eprintln!("Failed to request menu tooltip: {error}");
            return changed;
        }

        self.tooltip_source_id = Some(source_id);
        self.open_tooltip_target = Some(target);
        changed = true;
        changed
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
        Some((MenuTooltipTarget::Entry(entry_index), tooltip))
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

        let style = self.appearance.get().tooltip_style();
        let max_text_width = (style.max_width - style.padding_x * 2.0).max(1.0);
        let fonts = self.fonts.as_ref()?;
        let intrinsic = build_paragraph(
            fonts,
            tooltip,
            style.font_size,
            style.font_families,
            style.text,
            100_000.0,
        );
        let paragraph = build_paragraph(
            fonts,
            tooltip,
            style.font_size,
            style.font_families,
            style.text,
            max_text_width,
        );
        let popup_width = (intrinsic.longest_line().ceil() + 1.0 + style.padding_x * 2.0)
            .min(style.max_width.max(1.0));
        let popup_height = paragraph.height() + style.padding_y * 2.0;
        let popup_left = (target_rect.left + (target_rect.width() - popup_width) * 0.5).max(0.0);
        let popup_top = (target_rect.bottom + style.offset_y).max(0.0);
        let source_id = PopupSourceId::new();
        Some((
            source_id,
            TooltipPopupRequest {
                text: tooltip.to_owned(),
                style,
                logical_position: Point::new(popup_left, popup_top),
                screen_position: PhysicalPosition::new(
                    self.screen_position.x + popup_left.round() as i32,
                    self.screen_position.y + popup_top.round() as i32,
                ),
                logical_width: popup_width as f64,
                logical_height: popup_height as f64,
                native_owner: self.request.native_owner,
            },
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
