//! Row and control colors for popups painted over a native menu material.
//!
//! Every popup leaves its panel to the material where the backend installs
//! one, but its colors were chosen against an opaque panel. Over glass the
//! dark row hover barely differs from the material; opaque control fills (the
//! menus' action button grid and two-sided toggle, the color picker's channel
//! fields) read as solid tiles punched into the popup; and borders and
//! separators nearly vanish. This module derives material variants of the
//! caller's colors.
//!
//! A popup describes what it paints over with a [`Backdrop`], derived from
//! the opaque panel color its own colors were chosen against. That color, not
//! the application's current appearance, decides the material's theme:
//! callers configure popups with styles they captured whenever they chose to
//! (a retained widget may keep one from before a theme change), and the
//! material must suit the text actually painted on it. Menus read every color
//! from the live appearance, so their backdrop follows it.
//!
//! Callers pass every color through the backdrop. When the system material
//! is unavailable or the presenter uses an opaque surface, the popup paints
//! its own panel with the caller's colors. High contrast also keeps its
//! opaque panel so text sits on the background its palette was chosen for.
//!
//! Text, focus outlines and the selected segment keep their full opacity: they
//! carry state and must stay as legible as on an opaque panel. Disabled
//! foregrounds are the exception: the palettes' disabled colors were chosen
//! against an opaque panel and sit too close to enabled text on glass (on dark
//! glass the translucent disabled white shows nearly as bright as a label), so
//! disabled entries, icons and buttons take a dimmer glass role instead, and
//! disabled buttons drop their fill to keep only their outline.

use crate::{
    WindowTheme,
    appearance::{
        styles::{ButtonColors, SegmentedControlColors},
        theme::Appearance,
    },
    graphics::Color,
};

/// Share of a control fill's opacity kept over the material. A light tint is
/// enough to mark a control's bounds and its hover and press states while the
/// glass stays visible through it.
const MATERIAL_FILL_OPACITY: f32 = 0.3;

/// Edges over the material follow the system's convention for lines on
/// glass: a translucent line in the opposite luminance of the theme, so it
/// stands out against whatever the glass shows. Light glass needs less alpha
/// for the same contrast as dark glass.
const DARK_MATERIAL_EDGE: Color = Color::from_argb(64, 255, 255, 255);
const LIGHT_MATERIAL_EDGE: Color = Color::from_argb(46, 0, 0, 0);

/// Row hover over dark glass. The dark material is a lighter gray than the
/// opaque dark panel the palette's hover color was chosen for, so that color
/// barely differs from the glass. A translucent white lifts the row instead.
const DARK_MATERIAL_HOVER: Color = Color::from_argb(46, 255, 255, 255);

/// Disabled labels and icons over glass: the theme's label color (white on
/// dark glass, black on light glass) at roughly the quarter opacity AppKit uses
/// for disabled control text, so they stand clearly apart from enabled ones.
/// Dark glass keeps a little more, since thin icon strokes in translucent white
/// otherwise fade into the brighter parts of the material.
const DARK_MATERIAL_DISABLED: Color = Color::from_argb(77, 255, 255, 255);
const LIGHT_MATERIAL_DISABLED: Color = Color::from_argb(66, 0, 0, 0);

/// Rec. 709 luma, in 0-255 sRGB units, below which a panel reads as dark. The
/// midpoint separates the palettes' dark and light panels with a wide margin.
const DARK_PANEL_LUMA: f32 = 128.0;

/// The theme of glass that suits colors chosen against `panel`, an opaque
/// panel fill: dark glass for a dark panel and light glass for a light one.
pub(crate) fn theme_of(panel: Color) -> WindowTheme {
    let luma = 0.2126 * f32::from(panel.r())
        + 0.7152 * f32::from(panel.g())
        + 0.0722 * f32::from(panel.b());
    if luma < DARK_PANEL_LUMA {
        WindowTheme::Dark
    } else {
        WindowTheme::Light
    }
}

/// Retained panel decorations selected by the window backend. Native material
/// coverage is decided separately for each frame and can suppress these paints.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct PopupChrome {
    pub(crate) rounded: bool,
    pub(crate) border: bool,
    pub(crate) interactive_shadow: bool,
}

impl PopupChrome {
    pub(crate) fn radius(self, requested: f32) -> f32 {
        if self.rounded { requested } else { 0.0 }
    }

    pub(crate) fn shadow(self, focusable: bool) -> bool {
        !focusable || self.interactive_shadow
    }
}

/// What a popup paints with for one frame: the application's appearance, and
/// whether a native material shows behind the window.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct PopupSurface {
    pub(crate) chrome: PopupChrome,
    pub(crate) appearance: Appearance,
    pub(crate) material: bool,
}

impl PopupSurface {
    /// The backdrop for content whose colors were chosen against the opaque
    /// `panel` fill.
    pub(crate) fn backdrop_for(self, panel: Color) -> Backdrop {
        Backdrop::for_content(panel, self.appearance, self.material)
    }

    /// The backdrop for content that paints every color from the appearance.
    pub(crate) fn backdrop(self) -> Backdrop {
        Backdrop::for_appearance(self.appearance, self.material)
    }
}

/// What a popup's content paints over.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Backdrop {
    /// The popup's own opaque panel; every color stays as given.
    Opaque,
    /// The backend's material, in the theme the content's colors suit.
    Glass(WindowTheme),
}

impl Backdrop {
    /// The backdrop for content whose colors were chosen against the opaque
    /// `panel` fill, in `appearance`'s contrast, when a native `material`
    /// shows behind the window.
    pub(crate) fn for_content(panel: Color, appearance: Appearance, material: bool) -> Self {
        if material && !appearance.has_high_contrast() {
            Self::Glass(theme_of(panel))
        } else {
            Self::Opaque
        }
    }

    /// The backdrop for content that paints every color from `appearance`.
    pub(crate) fn for_appearance(appearance: Appearance, material: bool) -> Self {
        Self::for_content(appearance.panel_fill_color(), appearance, material)
    }

    /// Whether the material, rather than the popup's own fill and border,
    /// forms the panel.
    pub(crate) fn covers_panel(self) -> bool {
        matches!(self, Self::Glass(_))
    }

    /// A control fill, keeping its color but less of its opacity over glass.
    pub(crate) fn fill(self, color: Color) -> Color {
        match self {
            Self::Opaque => color,
            Self::Glass(_) => translucent(color),
        }
    }

    /// The color of borders and separators, `opaque` on an opaque panel.
    pub(crate) fn edge(self, opaque: Color) -> Color {
        match self {
            Self::Opaque => opaque,
            Self::Glass(theme) => glass_edge(theme),
        }
    }

    /// The hover fill of a popup row, `opaque` on an opaque panel. Light glass
    /// keeps the opaque hover color too, which already contrasts with it.
    pub(crate) fn hover_row(self, opaque: Color) -> Color {
        match self {
            Self::Glass(WindowTheme::Dark) => DARK_MATERIAL_HOVER,
            Self::Opaque | Self::Glass(WindowTheme::Light) => opaque,
        }
    }

    /// The color of disabled labels and icons, `opaque` on an opaque panel.
    pub(crate) fn disabled_text(self, opaque: Color) -> Color {
        match self {
            Self::Opaque => opaque,
            Self::Glass(theme) => glass_disabled(theme),
        }
    }

    /// Button colors over this backdrop. Over glass, fills become translucent,
    /// a disabled button keeps only its outline (no fill), and its label or
    /// icon takes the glass disabled color.
    pub(crate) fn buttons(self, colors: ButtonColors) -> ButtonColors {
        let Self::Glass(theme) = self else {
            return colors;
        };
        ButtonColors {
            fill_top: translucent(colors.fill_top),
            fill_bottom: translucent(colors.fill_bottom),
            hover_fill_top: translucent(colors.hover_fill_top),
            hover_fill_bottom: translucent(colors.hover_fill_bottom),
            pressed_fill_top: translucent(colors.pressed_fill_top),
            pressed_fill_bottom: translucent(colors.pressed_fill_bottom),
            disabled_fill_top: Color::TRANSPARENT,
            disabled_fill_bottom: Color::TRANSPARENT,
            border: glass_edge(theme),
            disabled_text: glass_disabled(theme),
            ..colors
        }
    }

    pub(crate) fn segments(self, colors: SegmentedControlColors) -> SegmentedControlColors {
        let Self::Glass(theme) = self else {
            return colors;
        };
        SegmentedControlColors {
            fill_top: translucent(colors.fill_top),
            fill_bottom: translucent(colors.fill_bottom),
            hover_fill_top: translucent(colors.hover_fill_top),
            hover_fill_bottom: translucent(colors.hover_fill_bottom),
            border: glass_edge(theme),
            ..colors
        }
    }
}

fn translucent(color: Color) -> Color {
    color.with_a((f32::from(color.a()) * MATERIAL_FILL_OPACITY).round() as u8)
}

fn glass_disabled(theme: WindowTheme) -> Color {
    match theme {
        WindowTheme::Dark => DARK_MATERIAL_DISABLED,
        WindowTheme::Light => LIGHT_MATERIAL_DISABLED,
    }
}

fn glass_edge(theme: WindowTheme) -> Color {
    match theme {
        WindowTheme::Dark => DARK_MATERIAL_EDGE,
        WindowTheme::Light => LIGHT_MATERIAL_EDGE,
    }
}

#[cfg(test)]
mod tests {
    use crate::{appearance::theme::Contrast, popup::drawing::material::*};

    #[test]
    fn glass_fills_are_translucent_but_state_colors_stay_opaque() {
        let opaque = Color::from_argb(255, 10, 20, 30);
        let accent = Color::from_argb(255, 0, 120, 255);
        let colors = Backdrop::Glass(WindowTheme::Dark).segments(SegmentedControlColors {
            fill_top: opaque,
            fill_bottom: opaque,
            hover_fill_top: opaque,
            hover_fill_bottom: opaque,
            selected_fill_top: accent,
            selected_fill_bottom: accent,
            border: opaque,
            focused_border: accent,
            text: opaque,
            selected_text: opaque,
        });

        assert_eq!(colors.fill_top, Color::from_argb(77, 10, 20, 30));
        assert_eq!(colors.hover_fill_bottom.a(), 77);
        assert_eq!(colors.selected_fill_top, accent);
        assert_eq!(colors.focused_border, accent);
        assert_eq!(colors.text, opaque);
    }

    #[test]
    fn glass_edges_and_hover_suit_the_theme_of_the_glass() {
        // Dark glass gets a light edge and light glass a dark one.
        let opaque = Color::from_argb(255, 10, 20, 30);
        let dark = Backdrop::Glass(WindowTheme::Dark).edge(opaque);
        let light = Backdrop::Glass(WindowTheme::Light).edge(opaque);
        assert!(dark.r() > 200 && dark.a() < 255);
        assert!(light.r() < 50 && light.a() < 255);

        // Dark glass lifts the hovered row; light glass keeps the given hover.
        assert_eq!(
            Backdrop::Glass(WindowTheme::Dark).hover_row(opaque),
            DARK_MATERIAL_HOVER
        );
        assert_eq!(
            Backdrop::Glass(WindowTheme::Light).hover_row(opaque),
            opaque
        );
    }

    #[test]
    fn disabled_controls_over_glass_are_dim_and_unfilled() {
        for (appearance, theme) in [
            (Appearance::Dark, WindowTheme::Dark),
            (Appearance::Light, WindowTheme::Light),
        ] {
            let backdrop = Backdrop::Glass(theme);
            let disabled = backdrop.disabled_text(appearance.disabled_text_color());
            // White on dark glass and black on light glass, well below the
            // opacity of an enabled label.
            let channel = if theme == WindowTheme::Dark { 255 } else { 0 };
            assert_eq!(
                (disabled.r(), disabled.g(), disabled.b()),
                (channel, channel, channel)
            );
            assert!(disabled.a() < 128);

            let button = appearance.button_style().colors;
            let colors = backdrop.buttons(button);
            assert_eq!(colors.disabled_text, disabled);
            assert_eq!(colors.disabled_fill_top, Color::TRANSPARENT);
            assert_eq!(colors.disabled_fill_bottom, Color::TRANSPARENT);
            // The outline stays, and enabled labels keep their full color.
            assert_eq!(colors.border, backdrop.edge(button.border));
            assert_eq!(colors.text, button.text);
        }
    }

    #[test]
    fn an_opaque_backdrop_keeps_every_color() {
        let opaque = Color::from_argb(255, 10, 20, 30);
        let backdrop = Backdrop::Opaque;
        assert!(!backdrop.covers_panel());
        assert_eq!(backdrop.fill(opaque), opaque);
        assert_eq!(backdrop.edge(opaque), opaque);
        assert_eq!(backdrop.hover_row(opaque), opaque);
        let button = Appearance::Dark.button_style().colors;
        assert_eq!(backdrop.buttons(button).fill_top, button.fill_top);
        assert_eq!(backdrop.buttons(button).disabled_text, button.disabled_text);
        assert_eq!(
            backdrop.buttons(button).disabled_fill_top,
            button.disabled_fill_top
        );
        assert_eq!(backdrop.disabled_text(opaque), opaque);
    }

    #[test]
    fn the_glass_theme_follows_the_panel_the_colors_were_chosen_for() {
        for (base, theme) in [
            (Appearance::Dark, WindowTheme::Dark),
            (Appearance::Light, WindowTheme::Light),
        ] {
            assert_eq!(theme_of(base.panel_fill_color()), theme);
            for appearance in [base, base.with_contrast(Contrast::Increased)] {
                for material in [false, true] {
                    let expected = if material && !appearance.has_high_contrast() {
                        Backdrop::Glass(theme)
                    } else {
                        Backdrop::Opaque
                    };
                    assert_eq!(Backdrop::for_appearance(appearance, material), expected);
                }
            }
        }

        // Colors captured for one theme keep their glass in another.
        let panel = Appearance::Dark.panel_fill_color();
        assert_eq!(
            Backdrop::for_content(panel, Appearance::Light, true),
            Backdrop::Glass(WindowTheme::Dark)
        );
        assert_eq!(
            Backdrop::for_content(panel, Appearance::Light, false),
            Backdrop::Opaque
        );
    }
}
