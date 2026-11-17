//! Menu painting, including icons, toggles, action grids and row indicators.
//!
//! Input selection and geometry belong to the parent menu module. Callers provide
//! the popup-local logical size, font manager and resolved appearance for this
//! paint. No preference lookup occurs here. Shared drawing owns gradient
//! construction; this module retains the explicit antialias choice for toggle seams.

use crate::{
    FontContext, GuiResult,
    drawing::{
        draw_control_outline, draw_vertical_gradient_rect,
        draw_vertical_gradient_rect_with_anti_alias,
    },
    graphics::{Canvas, Color, Paint, Point, RRect, Rect, paint::Style},
    popup_runtime::{
        drawing::{
            MENU_PANEL_RADIUS, build_paragraph, clip_to_popup_panel, draw_popup_border,
            draw_popup_panel_fill, draw_popup_shadow, menu_entry_text_color,
        },
        material::PopupSurface,
        menu::{
            LABEL_FONT_SIZE, MENU_PADDING, MenuPopup, MenuToggleSide, action_grid_button_rects,
            grids, label_inset, label_x, menu_entry_height, menu_toggle_rect,
        },
    },
    theme,
    widgets::{
        ActionButton, Icon, IconStyle, PopupMenuButton, PopupMenuEntry, SegmentedControlStyle,
        Widget, build_ellipsized_line,
    },
};

#[cfg(test)]
mod tests;

/// Logical side of a menu entry's icon square.
const ENTRY_ICON_SIZE: f32 = 16.0;

/// Absolute logical stroke width of menu entry icons.
const ENTRY_ICON_STROKE_WIDTH: f32 = 2.0;

/// Offset of an entry icon's square from the row's left edge and top, in
/// logical pixels: it sits in the row's leading gutter, vertically centered
/// in the standard row height.
const ENTRY_ICON_OFFSET: Point = Point::new(13.0, 8.0);

/// The compiled icon of each entry that shows one, in entry order. Colors are
/// set per paint (see `draw_menu_icon`); geometry and stroke stay fixed.
fn entry_icons(entries: &[PopupMenuEntry]) -> Vec<Option<Icon>> {
    entries
        .iter()
        .map(|entry| {
            entry.icon().map(|definition| {
                Icon::from_definition(definition)
                    .expect("popup menu icon definitions are valid static vectors")
                    .with_style(IconStyle {
                        size: ENTRY_ICON_SIZE,
                        stroke_width: ENTRY_ICON_STROKE_WIDTH,
                        absolute_stroke_width: true,
                        ..IconStyle::default()
                    })
            })
        })
        .collect()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ControlHighlight<T> {
    Pointer(T),
    Keyboard(T),
}

impl MenuPopup {
    pub(crate) fn render(
        &mut self,
        canvas: &Canvas,
        fonts: &FontContext,
        width: f32,
        height: f32,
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

        let has_icons = self
            .request
            .entries
            .iter()
            .any(|entry| entry.icon().is_some());

        if self.grid_controls.as_ref().is_none_or(|controls| {
            controls.appearance != appearance || controls.backdrop != backdrop
        }) {
            self.grid_controls = Some(grids::Controls::new(
                &self.request.entries,
                appearance,
                backdrop,
                &self.producer,
            ));
        }

        if self.entry_icons.is_none() {
            self.entry_icons = Some(entry_icons(&self.request.entries));
        }

        // Scrolled rows stop at the padding, and rows out of view are not
        // painted. A menu that fits paints as before, without a clip.
        let viewport = self.rows_viewport(width);
        let scrolls = self.max_scroll_offset() > 0.0;

        if scrolls {
            canvas.save();
            canvas.clip_rect(viewport, true);
        }

        // Walk offsets once. item_rect computes a prefix sum and would make
        // painting a long history menu quadratic even when most rows are hidden.
        let mut top = MENU_PADDING - self.scroll_offset;
        for index in 0..self.request.entries.len() {
            let height = menu_entry_height(&self.request.entries[index]);
            let row = Rect::from_xywh(0.0, top, width, height);
            top += height;

            if row.bottom < viewport.top || row.top > viewport.bottom {
                continue;
            }

            self.render_entry(canvas, fonts, index, row, surface, has_icons)?;
        }

        if scrolls {
            canvas.restore();
        }

        Ok(())
    }

    // Control storage is prepared once before rows paint. Each row borrows its
    // entry directly so rendering does not copy the menu model or its labels.
    fn render_entry(
        &mut self,
        canvas: &Canvas,
        fonts: &FontContext,
        index: usize,
        item_rect: Rect,
        surface: PopupSurface,
        has_icons: bool,
    ) -> GuiResult<()> {
        let (appearance, backdrop) = (surface.appearance, surface.backdrop());
        let entry = &self.request.entries[index];
        let width = item_rect.width();

        match entry {
            PopupMenuEntry::Header { label } => {
                let paragraph = build_paragraph(
                    fonts,
                    label,
                    15.0,
                    theme::FONT_FAMILIES,
                    appearance.text_color(),
                    (width - 28.0).max(1.0),
                );

                let text_y =
                    item_rect.top + ((item_rect.height() - paragraph.height()) * 0.5).max(0.0);
                let text_x = ((width - paragraph.longest_line()) * 0.5).max(14.0);
                paragraph.paint(canvas, Point::new(text_x, text_y));
            }

            PopupMenuEntry::Toggle {
                left_label,
                right_label,
                selected_right,
                ..
            } => {
                let highlight = if self.hovered_index == Some(index) {
                    self.toggle_side_at(index, self.cursor_position)
                        .map(ControlHighlight::Pointer)
                } else {
                    self.keyboard_toggle_side(index)
                        .map(ControlHighlight::Keyboard)
                };

                let mut style = appearance.segmented_control_style();
                style.colors = backdrop.segments(style.colors);
                draw_menu_toggle(
                    canvas,
                    fonts,
                    item_rect,
                    [left_label, right_label],
                    *selected_right,
                    highlight,
                    &style,
                );
            }
            PopupMenuEntry::ButtonGrid { columns, buttons } => {
                let highlight = if self.hovered_index == Some(index) {
                    self.action_grid_button_at(index, self.cursor_position)
                        .map(ControlHighlight::Pointer)
                } else {
                    self.keyboard_grid_button(index)
                        .map(ControlHighlight::Keyboard)
                };

                draw_menu_button_grid(
                    canvas,
                    fonts,
                    item_rect,
                    *columns,
                    buttons,
                    highlight,
                    &mut self
                        .grid_controls
                        .as_mut()
                        .expect("menu controls are initialized before painting rows")
                        .rows[index],
                )?;
            }
            PopupMenuEntry::Separator => {
                let mut line = Paint::default();
                line.set_anti_alias(true);
                line.set_color(backdrop.edge(appearance.border_color()));
                line.set_stroke_width(1.0);

                canvas.draw_line(
                    Point::new(14.0, item_rect.center_y()),
                    Point::new((width - 14.0).max(14.0), item_rect.center_y()),
                    &line,
                );
            }

            PopupMenuEntry::Action {
                label,
                enabled,
                active,
                ..
            }
            | PopupMenuEntry::Submenu {
                label,
                enabled,
                active,
                ..
            } => {
                let highlighted = *enabled
                    && (self.hovered_index == Some(index)
                        || (self.hovered_index.is_none() && self.keyboard_index() == Some(index)));

                if *active {
                    let (top, bottom) = if highlighted {
                        (
                            appearance.selected_row_hover_top_color(),
                            appearance.selected_row_hover_bottom_color(),
                        )
                    } else {
                        (
                            appearance.selected_row_top_color(),
                            appearance.selected_row_bottom_color(),
                        )
                    };

                    draw_vertical_gradient_rect(canvas, item_rect, top, bottom);
                } else if highlighted && appearance.has_high_contrast() {
                    let mut fill = Paint::default();
                    fill.set_color(appearance.selected_row_top_color());
                    canvas.draw_rect(item_rect, &fill);
                } else if self.hovered_index == Some(index) && *enabled {
                    let mut hover_fill = Paint::default();
                    hover_fill.set_anti_alias(true);
                    hover_fill.set_color(backdrop.hover_row(appearance.hover_row_color()));
                    canvas.draw_rect(item_rect, &hover_fill);
                } else if self.hovered_index.is_none()
                    && self.keyboard_index() == Some(index)
                    && *enabled
                {
                    let mut active_fill = Paint::default();
                    active_fill.set_anti_alias(true);
                    active_fill.set_color(appearance.selected_row_top_color());
                    canvas.draw_rect(item_rect, &active_fill);
                }

                let text_color = menu_entry_text_color(
                    appearance,
                    backdrop,
                    *enabled,
                    *active || (highlighted && appearance.has_high_contrast()),
                );

                let text_x = label_x(has_icons);
                let text_width = width - label_inset(entry, has_icons);
                let has_chevron = matches!(entry, PopupMenuEntry::Submenu { .. });

                // A row has room for one line. Submenus grow to fit their
                // labels (see `submenu_width`); what still does not fit is cut
                // short rather than wrapped onto a second line the row cannot
                // show.
                let paragraph = build_ellipsized_line(
                    fonts,
                    label,
                    LABEL_FONT_SIZE,
                    theme::FONT_FAMILIES,
                    text_color,
                    text_width,
                );

                let text_y =
                    item_rect.top + ((item_rect.height() - paragraph.height()) * 0.5).max(0.0);
                paragraph.paint(canvas, Point::new(text_x, text_y));

                if let Some(icon) = self
                    .entry_icons
                    .as_mut()
                    .and_then(|icons| icons.get_mut(index))
                    .and_then(Option::as_mut)
                {
                    draw_menu_icon(canvas, fonts, item_rect, icon, text_color)?;
                }

                if entry.dirty() {
                    draw_menu_dirty_indicator(canvas, item_rect, width, has_chevron, text_color);
                }

                if has_chevron {
                    draw_menu_chevron(canvas, item_rect, width, text_color);
                }
            }
        }

        Ok(())
    }
}

fn draw_menu_chevron(canvas: &Canvas, item_rect: Rect, width: f32, color: Color) {
    let center_x = (width - 19.0).max(14.0);
    let center_y = item_rect.center_y();
    let size = 4.5;

    let mut paint = Paint::default();
    paint.set_anti_alias(true);
    paint.set_color(color);
    paint.set_style(Style::Stroke);
    paint.set_stroke_width(1.75);

    canvas.draw_line(
        Point::new(center_x - size, center_y - size),
        Point::new(center_x, center_y),
        &paint,
    );

    canvas.draw_line(
        Point::new(center_x, center_y),
        Point::new(center_x - size, center_y + size),
        &paint,
    );
}

fn draw_menu_dirty_indicator(
    canvas: &Canvas,
    item_rect: Rect,
    width: f32,
    has_chevron: bool,
    color: Color,
) {
    let center_x = if has_chevron {
        (width - 33.0).max(14.0)
    } else {
        (width - 20.0).max(14.0)
    };

    let center_y = item_rect.center_y();

    let mut paint = Paint::default();
    paint.set_anti_alias(true);
    paint.set_color(color);
    canvas.draw_circle((center_x, center_y), 3.5, &paint);
}

/// Paint a retained entry icon in `color` at its place in `item_rect`. Only
/// the color and the square change between paints, so this allocates nothing.
fn draw_menu_icon(
    canvas: &Canvas,
    fonts: &FontContext,
    item_rect: Rect,
    icon: &mut Icon,
    color: Color,
) -> GuiResult<()> {
    let icon_rect = Rect::from_xywh(
        ENTRY_ICON_OFFSET.x,
        item_rect.top + ENTRY_ICON_OFFSET.y,
        ENTRY_ICON_SIZE,
        ENTRY_ICON_SIZE,
    );
    icon.set_color(color);
    <Icon as Widget<()>>::layout(icon, fonts, icon_rect)?;
    <Icon as Widget<()>>::draw(icon, canvas, fonts, false)
}

fn draw_menu_toggle(
    canvas: &Canvas,
    fonts: &FontContext,
    item_rect: Rect,
    labels: [&str; 2],
    selected_right: bool,
    highlight: Option<ControlHighlight<MenuToggleSide>>,
    style: &SegmentedControlStyle,
) {
    let rect = menu_toggle_rect(item_rect);
    let left_rect = Rect::from_xywh(rect.left, rect.top, rect.width() * 0.5, rect.height());

    let right_rect = Rect::from_xywh(
        left_rect.right,
        rect.top,
        rect.width() - left_rect.width(),
        rect.height(),
    );

    let border_radius = style.border_radius;
    let border_width = style.border_width;
    let outer_rrect = RRect::new_rect_xy(rect, border_radius, border_radius);

    let save_count = canvas.save();
    canvas.clip_rrect(outer_rrect, true);

    for (segment_rect, label, selected, hovered) in [
        (
            left_rect,
            labels[0],
            !selected_right,
            highlight == Some(ControlHighlight::Pointer(MenuToggleSide::Left)),
        ),
        (
            right_rect,
            labels[1],
            selected_right,
            highlight == Some(ControlHighlight::Pointer(MenuToggleSide::Right)),
        ),
    ] {
        let (top_color, bottom_color) = if selected {
            (
                style.colors.selected_fill_top,
                style.colors.selected_fill_bottom,
            )
        } else if hovered {
            (style.colors.hover_fill_top, style.colors.hover_fill_bottom)
        } else {
            (style.colors.fill_top, style.colors.fill_bottom)
        };

        draw_vertical_gradient_rect_with_anti_alias(
            canvas,
            segment_rect,
            top_color,
            bottom_color,
            false,
        );

        draw_menu_toggle_label(
            canvas,
            fonts,
            segment_rect,
            label,
            if selected {
                style.colors.selected_text
            } else {
                style.colors.text
            },
        );
    }

    let mut divider = Paint::default();
    divider.set_anti_alias(true);
    divider.set_color(style.colors.border);
    divider.set_stroke_width(border_width);

    canvas.draw_line(
        Point::new(left_rect.right, rect.top + 1.0),
        Point::new(left_rect.right, rect.bottom - 1.0),
        &divider,
    );

    canvas.restore_to_count(save_count);

    let mut border = Paint::default();
    border.set_anti_alias(true);
    border.set_style(Style::Stroke);
    border.set_stroke_width(border_width);
    border.set_color(style.colors.border);
    canvas.draw_round_rect(rect, border_radius, border_radius, &border);

    if let Some(ControlHighlight::Keyboard(side)) = highlight {
        // Keep the applied value's fill visible while marking the draft target,
        // including when focus starts on the already-selected half. Inset the
        // stroke so it stays inside that half and never covers its neighbor.
        let focused = match side {
            MenuToggleSide::Left => left_rect,
            MenuToggleSide::Right => right_rect,
        };

        draw_control_outline(
            canvas,
            focused,
            border_radius,
            style.focused_border_width,
            style.colors.focused_border,
        );
    }
}

fn draw_menu_toggle_label(
    canvas: &Canvas,
    fonts: &FontContext,
    rect: Rect,
    label: &str,
    color: Color,
) {
    let paragraph = build_paragraph(
        fonts,
        label,
        14.0,
        theme::FONT_FAMILIES,
        color,
        (rect.width() - 12.0).max(1.0),
    );

    let text_x = rect.left + ((rect.width() - paragraph.longest_line()) * 0.5).max(6.0);
    let text_y = rect.top + ((rect.height() - paragraph.height()) * 0.5).max(0.0);
    paragraph.paint(canvas, Point::new(text_x, text_y));
}

fn draw_menu_button_grid(
    canvas: &Canvas,
    fonts: &FontContext,
    item_rect: Rect,
    columns: usize,
    buttons: &[PopupMenuButton],
    highlight: Option<ControlHighlight<usize>>,
    controls: &mut [ActionButton<PopupMenuButton>],
) -> GuiResult<()> {
    for (index, (control, rect)) in controls
        .iter_mut()
        .zip(action_grid_button_rects(item_rect, columns, buttons))
        .enumerate()
    {
        control.draw_composite(
            canvas,
            fonts,
            rect,
            highlight == Some(ControlHighlight::Pointer(index)),
            highlight == Some(ControlHighlight::Keyboard(index)),
        )?;
    }

    Ok(())
}

#[cfg(test)]
mod drawing_tests {
    //! Raster baselines for ordinary rows and the explicit toggle antialias policy.
    use crate::{drawing::tests, popup_runtime::menu::render};
    use std::io;

    #[test]
    fn vertical_gradient_matches_raster_baseline() -> io::Result<()> {
        tests::assert_gradient_pixels(
            |canvas, rect, top, bottom, _| {
                render::draw_vertical_gradient_rect(canvas, rect, top, bottom);
            },
            true,
        )
    }

    #[test]
    fn explicit_antialias_gradient_matches_raster_baseline() -> io::Result<()> {
        for anti_alias in [true, false] {
            tests::assert_gradient_pixels(
                render::draw_vertical_gradient_rect_with_anti_alias,
                anti_alias,
            )?;
        }

        Ok(())
    }
}
