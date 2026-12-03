//! Shared popup paragraph construction and panel/chrome painting.
//!
//! Callers supply text, colors, geometry and fonts; this module does not manage
//! input, popup state or window creation. The caller supplies resolved native decorations.
//!
//! Where a system material shows behind a popup window (macOS glass, Windows
//! acrylic), the window's shadow comes from the material's shape, so the
//! retained shadow is never painted. The fill and border are the material's too, and
//! painting them would cover the glass, except in high contrast, whose
//! matched colors need their own opaque panel (see `material`). Row and
//! control colors over the panel come from `material` as well.

pub(crate) mod material;
pub(crate) mod menu_icon;

use crate::{
    FontContext,
    appearance::theme::{Appearance, RowHighlight},
    graphics::{
        AutoCanvasRestore, Canvas, Color, Paint, Point, RRect, Rect,
        canvas::AutoRestoredCanvas,
        drawing,
        paint::Style,
        text::{Paragraph, ParagraphBuilder, ParagraphStyle, TextStyle},
    },
    popup::drawing::material::{Backdrop, PopupSurface},
    widgets::overlays::popup_menu::geometry::LABEL_MARGIN,
};

#[cfg(test)]
mod tests;

pub(crate) fn build_paragraph(
    fonts: &FontContext,
    text: &str,
    font_size: f32,
    font_families: &[&str],
    color: Color,
    width: f32,
) -> Paragraph {
    let mut paragraph_style = ParagraphStyle::new();
    let mut text_style = TextStyle::new();
    text_style.set_font_size(font_size);
    text_style.set_color(color);
    text_style.set_font_families(font_families);
    paragraph_style.set_text_style(&text_style);

    let mut builder = ParagraphBuilder::new(&paragraph_style, fonts.collection());
    builder.push_style(&text_style);
    builder.add_text(text);
    builder.pop();

    let mut paragraph = builder.build();
    paragraph.layout(width.max(1.0));
    paragraph
}

/// Logical corner radius of menu panels (popup menus and the text field
/// context menu), before the backend's own corner policy. Their clip, shadow,
/// fill and border all follow this one shape.
pub(crate) const MENU_PANEL_RADIUS: f32 = 14.0;

/// Clear and paint the common menu panel. Keep the returned clip alive while
/// drawing entries so highlights stay inside the backend's rounded corners.
#[must_use = "keep the panel clip alive while drawing its contents"]
pub(crate) fn draw_menu_panel(
    canvas: &Canvas,
    panel_rect: Rect,
    surface: PopupSurface,
) -> (AutoRestoredCanvas<'_>, Backdrop) {
    canvas.clear(Color::TRANSPARENT);

    let radius = surface.chrome.radius(MENU_PANEL_RADIUS);
    let clip = clip_to_popup_panel(canvas, panel_rect, radius);
    let backdrop = surface.backdrop();

    draw_popup_shadow(
        canvas,
        Rect::from_xywh(
            panel_rect.left,
            panel_rect.top + 6.0,
            panel_rect.width(),
            panel_rect.height(),
        ),
        radius,
        Color::from_argb(36, 0, 0, 0),
        surface.chrome.shadow(true),
        surface.material,
    );

    let mut fill = Paint::default();
    fill.set_anti_alias(true);
    fill.set_color(surface.appearance.panel_fill_color());
    draw_popup_panel_fill(canvas, panel_rect, radius, &fill, backdrop);

    draw_popup_border(
        canvas,
        panel_rect,
        radius,
        1.0,
        surface.appearance.border_color(),
        surface.chrome.border,
        backdrop,
    );
    (clip, backdrop)
}

/// Center an inset rule in the gap between groups without giving it a label
/// or a selectable target.
pub(crate) fn draw_menu_separator(canvas: &Canvas, row: Rect, color: Color) {
    let mut line = Paint::default();
    line.set_anti_alias(true);
    line.set_color(color);
    line.set_stroke_width(1.0);
    let left = row.left + LABEL_MARGIN;
    canvas.draw_line(
        Point::new(left, row.center_y()),
        Point::new((row.right - LABEL_MARGIN).max(left), row.center_y()),
        &line,
    );
}

/// Paint a solid row highlight and return the ink for its label and icons.
/// Only an ordinary pointer hover takes its fill from the glass material.
pub(crate) fn draw_menu_highlight(
    canvas: &Canvas,
    rect: Rect,
    appearance: Appearance,
    backdrop: Backdrop,
    highlight: RowHighlight,
) -> Color {
    let (fill, text) = appearance.row_highlight_colors(highlight);
    let mut paint = Paint::default();
    paint.set_anti_alias(true);
    paint.set_color(match highlight {
        RowHighlight::Hover => backdrop.hover_row(fill),
        RowHighlight::Selection => fill,
    });
    canvas.draw_rect(rect, &paint);
    text
}

/// The label color of an ordinary entry or one on the active gradient. A
/// disabled entry uses the disabled role rather than muted secondary text,
/// which in light mode is nearly as dark as an enabled label; over glass that
/// role is the material's dimmer one (see `Backdrop::disabled_text`).
pub(crate) fn menu_entry_text_color(
    appearance: Appearance,
    backdrop: Backdrop,
    enabled: bool,
    emphasized: bool,
) -> Color {
    if !enabled {
        backdrop.disabled_text(appearance.disabled_text_color())
    } else if emphasized {
        appearance.selected_text_color()
    } else {
        appearance.text_color()
    }
}

/// Confine everything a popup paints to its panel's own shape, until the
/// returned guard drops.
///
/// Popup surfaces are exactly the panel's bounding box, so without this clip
/// anything square drawn at the edge shows past the rounded corners: a row
/// highlight at the top or bottom of a menu, and the offset retained shadow,
/// which inside the surface is only ever visible as dark corner wedges. With
/// a native material behind the window (macOS) such pixels would also sit
/// outside the material and gain the window shadow as a dark outline. A
/// backend with square panels gets a plain rectangle clip, which changes
/// nothing.
pub(crate) fn clip_to_popup_panel(
    canvas: &Canvas,
    rect: Rect,
    radius: f32,
) -> AutoRestoredCanvas<'_> {
    let clipped = AutoCanvasRestore::guard(canvas, true);
    canvas.clip_rrect(RRect::new_rect_xy(rect, radius, radius), true);
    clipped
}

/// Paint the retained shadow, unless a native `material` sits behind the
/// window: the window's own shadow then follows the material's shape, in
/// every contrast.
pub(crate) fn draw_popup_shadow(
    canvas: &Canvas,
    rect: Rect,
    radius: f32,
    color: Color,
    enabled: bool,
    material: bool,
) {
    if !enabled || material {
        return;
    }

    let mut shadow = Paint::default();
    shadow.set_anti_alias(true);
    shadow.set_color(color);
    draw_popup_panel_shape(canvas, rect, radius, &shadow);
}

pub(crate) fn draw_popup_panel_fill(
    canvas: &Canvas,
    rect: Rect,
    radius: f32,
    paint: &Paint,
    backdrop: Backdrop,
) {
    if backdrop.covers_panel() {
        return;
    }

    draw_popup_panel_shape(canvas, rect, radius, paint);
}

fn draw_popup_panel_shape(canvas: &Canvas, rect: Rect, radius: f32, paint: &Paint) {
    if radius > 0.0 {
        canvas.draw_round_rect(rect, radius, radius, paint);
    } else {
        canvas.draw_rect(rect, paint);
    }
}

pub(crate) fn draw_popup_border(
    canvas: &Canvas,
    rect: Rect,
    radius: f32,
    border_width: f32,
    color: Color,
    enabled: bool,
    backdrop: Backdrop,
) {
    if !enabled || border_width <= 0.0 || backdrop.covers_panel() {
        return;
    }

    let mut border = Paint::default();
    border.set_anti_alias(true);
    border.set_style(Style::Stroke);
    border.set_stroke_width(border_width);
    border.set_color(color);

    // A stroke is centered on its path, so one along the panel's own outline
    // would lose its outer half to `clip_to_popup_panel`. The shared inset
    // stroke keeps the whole configured thickness inside the panel, with its
    // curve parallel to the panel's corners.
    drawing::draw_round_rect_stroke(canvas, rect, radius, border_width, &border);
}

pub(crate) fn draw_divider(canvas: &Canvas, left: f32, width: f32, y: f32, color: Color) {
    let mut paint = Paint::default();
    paint.set_anti_alias(true);
    paint.set_color(color);
    canvas.draw_rect(Rect::from_xywh(left, y, width, 1.0), &paint);
}
