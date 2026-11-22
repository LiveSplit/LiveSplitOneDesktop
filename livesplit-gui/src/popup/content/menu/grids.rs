//! Named action controls retained by a composite menu's button rows.
//!
//! The parent owns arrow-key selection, activation and descendant tooltip lifetime.
//! Cells share the ordinary action control's geometry and painting. Models are
//! immutable for an open menu; rebuilding on a real palette change is bounded by
//! its button count and does not allocate or reparse vectors on unchanged frames.

use crate::{
    PopupCommandProducer,
    appearance::theme::Appearance,
    popup::{ActionButton, drawing::material::Backdrop},
    widgets::{Button, IconStyle, PopupMenuButton, PopupMenuEntry},
};

// The menu's icon inset and absolute stroke reproduce its original compact cells.
const ICON_INSET: f32 = 4.0;
const ICON_STROKE_WIDTH: f32 = 3.5;

pub(crate) struct Controls {
    pub(crate) appearance: Appearance,
    /// The backdrop the button colors were derived for.
    pub(crate) backdrop: Backdrop,
    pub(crate) rows: Vec<Vec<ActionButton<PopupMenuButton>>>,
}

impl Controls {
    pub(crate) fn new(
        entries: &[PopupMenuEntry],
        appearance: Appearance,
        backdrop: Backdrop,
        popups: &PopupCommandProducer,
    ) -> Self {
        let rows = entries
            .iter()
            .map(|entry| {
                let PopupMenuEntry::ButtonGrid { buttons, .. } = entry else {
                    return Vec::new();
                };
                buttons
                    .iter()
                    .map(|button| {
                        let mut style = appearance.button_style();
                        style.padding_x = ICON_INSET;
                        style.padding_y = ICON_INSET;
                        style.colors = backdrop.buttons(style.colors);
                        let colors = style.colors;
                        let stroke_width = button.icon_stroke_width.unwrap_or(ICON_STROKE_WIDTH);
                        ActionButton::new(
                            Button::with_style(*button, style).with_enabled(button.enabled),
                            |button| button.tooltip.unwrap_or(button.label),
                            appearance.tooltip_style(),
                            popups,
                        )
                        .with_icon(button.icon, move |state, enabled| IconStyle {
                            // Composite layout supplies the final cell bounds, rather
                            // than giving the vector an independent intrinsic size.
                            size: f32::MAX,
                            color: state.text_color(&colors, enabled),
                            stroke_width,
                            absolute_stroke_width: true,
                            ..IconStyle::default()
                        })
                        .expect("menu action icons have valid static vector definitions")
                    })
                    .collect()
            })
            .collect();
        Self {
            appearance,
            backdrop,
            rows,
        }
    }
}
