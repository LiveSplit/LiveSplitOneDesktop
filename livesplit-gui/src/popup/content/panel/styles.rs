//! Bind a custom panel's control colors to the same backdrop used by menu
//! items and color controls. Only the presenter knows whether a material is
//! actually visible. The opener supplies styles with the desired geometry.

use crate::{
    appearance::styles::{
        ButtonStyle, CardStyle, DropdownStyle, SegmentedControlStyle, SliderStyle, SurfaceStyle,
    },
    graphics::Color,
    popup::drawing::material::{Backdrop, theme_of},
};
use std::{cell::Cell, rc::Rc};

/// Styles bound to one opening. Children keep a read-only share of the
/// material selector. A nested list makes its own backdrop decision.
pub struct PopupStyles {
    glass: Backdrop,
    visible: Rc<Cell<bool>>,
}

impl PopupStyles {
    pub(crate) fn new(panel: Color) -> Self {
        Self {
            glass: Backdrop::Glass(theme_of(panel)),
            visible: Rc::new(Cell::new(false)),
        }
    }

    pub(crate) fn present(&self, backdrop: Backdrop) {
        self.visible.set(backdrop.covers_panel());
    }

    fn bind<S: Clone>(&self, base: S, change: impl FnOnce(&mut S, Backdrop)) -> SurfaceStyle<S> {
        let mut glass = base.clone();
        change(&mut glass, self.glass);
        SurfaceStyle::adaptive(base, glass, &self.visible)
    }

    pub fn button(&self, base: ButtonStyle) -> SurfaceStyle<ButtonStyle> {
        self.bind(base, |s, b| s.colors = b.buttons(s.colors))
    }

    pub fn segments(&self, base: SegmentedControlStyle) -> SurfaceStyle<SegmentedControlStyle> {
        self.bind(base, |s, b| s.colors = b.segments(s.colors))
    }

    pub fn dropdown(&self, base: DropdownStyle) -> SurfaceStyle<DropdownStyle> {
        self.bind(base, |s, b| {
            let c = &mut s.colors;
            c.fill = b.fill(c.fill);
            c.hover_fill = b.fill(c.hover_fill);
            c.pressed_fill = b.fill(c.pressed_fill);
            c.border = b.edge(c.border);
            c.disabled_text = b.disabled_text(c.disabled_text);
        })
    }

    /// Share the presenter's material decision with embedded content that
    /// paints the standard picker directly instead of using a styled widget.
    pub(crate) fn material_visible(&self) -> Rc<Cell<bool>> {
        self.visible.clone()
    }

    pub fn card(&self, base: CardStyle) -> SurfaceStyle<CardStyle> {
        self.bind(base, |s, b| {
            s.fill = b.fill(s.fill);
            s.border = b.edge(s.border);
            s.shadow = Color::TRANSPARENT;
        })
    }

    pub fn slider(&self, base: SliderStyle) -> SurfaceStyle<SliderStyle> {
        // The thumb and selected portion communicate the value. Keep them
        // legible while the empty rail picks up the separator color on glass.
        self.bind(base, |s, b| {
            s.track = b.edge(s.track);
            s.border = b.edge(s.border);
        })
    }
}
