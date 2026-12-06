//! Menu painting, including icons, toggles, action grids and row indicators.
//!
//! Input selection and geometry belong to the parent menu module. Callers provide
//! the popup-local logical size, font manager and resolved appearance for this
//! paint. No preference lookup occurs here. Shared drawing owns gradient
//! construction; this module retains the explicit antialias choice for toggle seams.

use crate::{
    FontContext, GuiResult,
    appearance::theme::{self, Appearance, RowHighlight},
    graphics::{
        Canvas, Color, Paint, Point, RRect, Rect,
        drawing::{
            draw_control_outline, draw_vertical_gradient_rect,
            draw_vertical_gradient_rect_with_anti_alias,
        },
        paint::Style,
        text::Paragraph,
    },
    popup::{
        ActionButton, PopupCommandProducer,
        content::menu::{
            LABEL_FONT_SIZE, MenuPopup, MenuToggleSide, grids, label_inset, label_x,
            layout::{action_grid_button_rects, menu_control_rect, toggle_halves},
        },
        drawing::{
            draw_menu_highlight, draw_menu_panel, draw_menu_separator,
            material::{Backdrop, PopupSurface},
            menu_entry_text_color, menu_icon,
        },
    },
    widgets::{
        Icon, PopupMenuButton, PopupMenuEntry, SegmentedControlStyle, build_ellipsized_line,
    },
};

#[cfg(test)]
mod tests;

/// Hit testing uses precisely the line and available width that a row paints.
pub(crate) fn entry_line(
    fonts: &FontContext,
    label: &str,
    color: Color,
    width: f32,
    font_size: f32,
) -> Paragraph {
    build_ellipsized_line(fonts, label, font_size, theme::FONT_FAMILIES, color, width)
}

/// Keep entry order so an iconless row still shares its neighbors' label column.
fn entry_icons(entries: &[PopupMenuEntry]) -> Vec<Option<Icon>> {
    entries
        .iter()
        .map(|entry| entry.icon().map(menu_icon::new))
        .collect()
}

/// What painting a menu measured and built, kept for its later paints and
/// for its tooltips.
#[derive(Default)]
pub(crate) struct PaintCache {
    // The presenter can round the requested width to a physical pixel. Keep
    // the actual text layout result for each painted row at that width.
    width: Option<f32>,
    clipped_captions: Vec<Option<bool>>,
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

impl PaintCache {
    /// The width the rows were last painted at, in logical pixels.
    pub(crate) fn width(&self) -> Option<f32> {
        self.width
    }

    /// Whether row `index` clipped its caption when it was last painted at
    /// `width`. None if no result was recorded for it at that width: it has
    /// not been painted since, or it is not an action or submenu row.
    pub(crate) fn clipped_caption(&self, index: usize) -> Option<bool> {
        self.clipped_captions.get(index).copied().flatten()
    }

    /// Make the cache fit a paint of `entries` at `width`, for `appearance`
    /// over `backdrop`: forget clipping measured at another width and build
    /// what is missing or was built for another palette.
    fn prepare(
        &mut self,
        entries: &[PopupMenuEntry],
        width: f32,
        appearance: Appearance,
        backdrop: Backdrop,
        producer: &PopupCommandProducer,
    ) {
        if self.width != Some(width) {
            self.width = Some(width);
            self.clipped_captions.clear();
            self.clipped_captions.resize(entries.len(), None);
        }

        if self.grid_controls.as_ref().is_none_or(|controls| {
            controls.appearance != appearance || controls.backdrop != backdrop
        }) {
            self.grid_controls = Some(grids::Controls::new(
                entries, appearance, backdrop, producer,
            ));
        }

        if self.entry_icons.is_none() {
            self.entry_icons = Some(entry_icons(entries));
        }
    }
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
        let appearance = surface.appearance;
        let (_panel, backdrop) = draw_menu_panel(canvas, Rect::from_wh(width, height), surface);
        self.paint.prepare(
            self.rows.entries(),
            width,
            appearance,
            backdrop,
            &self.producer,
        );

        let has_icons = self.rows.has_icons();

        // Scrolled rows stop at the padding, and rows out of view are not
        // painted. A menu that fits paints as before, without a clip.
        let viewport = self.rows_viewport(width);
        let scrolls = self.max_scroll_offset() > 0.0;

        if scrolls {
            canvas.save();
            canvas.clip_rect(viewport, true);
        }

        // Only the rows near the viewport are visited, so painting a long
        // menu costs what its visible rows cost.
        let rows = self
            .rows
            .rows_between(viewport.top, viewport.bottom, self.scroll_offset);

        for index in rows {
            let row = self.rows.rect(index, width, self.scroll_offset);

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
        let entry = &self.rows.entries()[index];
        let width = item_rect.width();

        match entry {
            PopupMenuEntry::Header { label } => {
                let paragraph = build_ellipsized_line(
                    fonts,
                    label,
                    self.text_scale.apply(theme::FONT_SIZE_CONTROL),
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
                selected,
                ..
            } => {
                let highlight = if self.hovered_index == Some(index) {
                    self.pointer
                        .position()
                        .and_then(|point| self.toggle_side_at(index, point))
                        .map(ControlHighlight::Pointer)
                } else {
                    self.keyboard_toggle_side(index)
                        .map(ControlHighlight::Keyboard)
                };

                let mut style = appearance.segmented_control_style();
                style.colors = backdrop.segments(style.colors);
                style.font_size = self.text_scale.apply(LABEL_FONT_SIZE);
                draw_menu_toggle(
                    canvas,
                    fonts,
                    item_rect,
                    [left_label, right_label],
                    *selected,
                    highlight,
                    &style,
                );
            }
            PopupMenuEntry::ButtonGrid { columns, buttons } => {
                let highlight = if self.hovered_index == Some(index) {
                    self.pointer
                        .position()
                        .and_then(|point| self.action_grid_button_at(index, point))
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
                        .paint
                        .grid_controls
                        .as_mut()
                        .expect("menu controls are initialized before painting rows")
                        .rows[index],
                )?;
            }
            PopupMenuEntry::Separator => {
                draw_menu_separator(canvas, item_rect, backdrop.edge(appearance.border_color()));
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
                // A pointer elsewhere in the menu temporarily hides its keyboard cursor.
                let highlight = match self.hovered_index {
                    Some(hovered) if hovered == index => Some(RowHighlight::Hover),
                    None if self.keyboard_index() == Some(index) => Some(RowHighlight::Selection),
                    _ => None,
                }
                .filter(|_| *enabled);

                let text_color = if *active {
                    let (top, bottom) = if highlight.is_some() {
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
                    menu_entry_text_color(appearance, backdrop, *enabled, true)
                } else if let Some(highlight) = highlight {
                    draw_menu_highlight(canvas, item_rect, appearance, backdrop, highlight)
                } else {
                    menu_entry_text_color(appearance, backdrop, *enabled, false)
                };

                let text_x = label_x(has_icons);
                let text_width = width - label_inset(entry, has_icons);
                let has_chevron = matches!(entry, PopupMenuEntry::Submenu { .. });

                // A row has room for one line. Submenus grow to fit their
                // labels (see `measured_width`); what still does not fit is cut
                // short rather than wrapped onto a second line the row cannot
                // show.
                let paragraph = entry_line(
                    fonts,
                    label,
                    text_color,
                    text_width,
                    self.text_scale.apply(LABEL_FONT_SIZE),
                );
                self.paint.clipped_captions[index] = Some(paragraph.is_truncated());

                let text_y =
                    item_rect.top + ((item_rect.height() - paragraph.height()) * 0.5).max(0.0);
                paragraph.paint(canvas, Point::new(text_x, text_y));

                if let Some(icon) = self
                    .paint
                    .entry_icons
                    .as_mut()
                    .and_then(|icons| icons.get_mut(index))
                    .and_then(Option::as_mut)
                {
                    menu_icon::draw(canvas, fonts, item_rect, icon, text_color)?;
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

fn draw_menu_toggle(
    canvas: &Canvas,
    fonts: &FontContext,
    item_rect: Rect,
    labels: [&str; 2],
    selected_side: MenuToggleSide,
    highlight: Option<ControlHighlight<MenuToggleSide>>,
    style: &SegmentedControlStyle,
) {
    let rect = menu_control_rect(item_rect);
    let [left_rect, right_rect] = toggle_halves(item_rect);

    let border_radius = style.border_radius;
    let border_width = style.border_width;
    let outer_rrect = RRect::new_rect_xy(rect, border_radius, border_radius);

    let save_count = canvas.save();
    canvas.clip_rrect(outer_rrect, true);

    for (segment_rect, label, selected, hovered) in [
        (
            left_rect,
            labels[0],
            selected_side == MenuToggleSide::Left,
            highlight == Some(ControlHighlight::Pointer(MenuToggleSide::Left)),
        ),
        (
            right_rect,
            labels[1],
            selected_side == MenuToggleSide::Right,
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
            style.font_size,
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
    font_size: f32,
    color: Color,
) {
    let paragraph = build_ellipsized_line(
        fonts,
        label,
        font_size,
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
    use crate::{graphics::drawing::tests, popup::content::menu::render};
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
