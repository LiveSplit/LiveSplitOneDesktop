//! Explicit contrast-color roles for application chrome, independent of the OS.
//!
//! Backends request increased contrast or supply a user-selected palette. This
//! module maps those roles into styles while preserving the selected light/dark
//! polarity unless system colors force it. Document colors, color swatches and
//! timer layout rendering are outside this contract and must retain their values.

use crate::{appearance::theme::ThemePalette, graphics::Color};

/// System contrast policy, independent of the application's saved Light/Dark.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Contrast {
    #[default]
    Standard,
    /// Strengthen the application's selected theme without forcing system colors.
    Increased,
    Forced(ContrastColors),
}

// Increased contrast keeps the selected light/dark polarity. These opaque roles
// give enabled text, links and selections at least 7:1 contrast. Disabled gray
// retains at least 4.5:1 on either canvas without looking like an enabled action.
// The brighter/darker blue highlights also distinguish selected rows from their
// canvas; neither palette changes metrics or document-authored colors.
pub(crate) const INCREASED_DARK: ContrastColors = ContrastColors {
    canvas: Color::BLACK,
    text: Color::WHITE,
    button: Color::BLACK,
    button_text: Color::WHITE,
    highlight: Color::from_rgb(117, 172, 255),
    highlight_text: Color::BLACK,
    disabled_text: Color::from_rgb(118, 118, 118),
    link: Color::from_rgb(117, 172, 255),
};

pub(crate) const INCREASED_LIGHT: ContrastColors = ContrastColors {
    canvas: Color::WHITE,
    text: Color::BLACK,
    button: Color::WHITE,
    button_text: Color::BLACK,
    highlight: Color::from_rgb(0, 56, 153),
    highlight_text: Color::WHITE,
    disabled_text: Color::from_rgb(118, 118, 118),
    link: Color::from_rgb(0, 56, 153),
};

/// Matched foreground/background roles from the user's contrast theme.
/// Preserve these pairs: arbitrary foregrounds need not contrast with another
/// role's background. Colors should be opaque, as returned by system palettes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ContrastColors {
    pub canvas: Color,
    pub text: Color,
    pub button: Color,
    pub button_text: Color,
    pub highlight: Color,
    pub highlight_text: Color,
    pub disabled_text: Color,
    pub link: Color,
}

impl ContrastColors {
    pub(crate) fn palette(self) -> ThemePalette {
        ThemePalette {
            text: self.text,
            selected_text: self.highlight_text,
            muted_text: self.text,
            disabled_text: self.disabled_text,
            link_text: self.link,
            link_hover_text: self.link,
            placeholder_text: self.text,
            border: self.text,
            focus_border: self.text,
            subtle_border: self.text,
            panel_background: self.canvas,
            panel_fill: self.canvas,
            input_fill: self.canvas,
            dark_row: self.canvas,
            light_row: self.canvas,
            hover_row: self.canvas,
            selected_row_top: self.highlight,
            selected_row_bottom: self.highlight,
            selected_row_hover_top: self.highlight,
            selected_row_hover_bottom: self.highlight,
            button_fill_top: self.button,
            button_fill_bottom: self.button,
            button_hover_fill_top: self.highlight,
            button_hover_fill_bottom: self.highlight,
            button_pressed_fill_top: self.highlight,
            button_pressed_fill_bottom: self.highlight,
            button_disabled_fill: self.button,
            button_disabled_text: self.disabled_text,
            scrollbar_thumb: self.text,
            scrollbar_thumb_hover: self.highlight,
            dropdown_hover_fill: self.canvas,
            dropdown_pressed_fill: self.canvas,
            dropdown_popup_fill: self.canvas,
            dropdown_popup_border: self.text,
            dropdown_popup_shadow: Color::TRANSPARENT,
            panel_shadow: Color::TRANSPARENT,
            card_shadow: Color::TRANSPARENT,
            tooltip_shadow: Color::TRANSPARENT,
            toggle_track_off: self.canvas,
            toggle_track_on: self.canvas,
            toggle_track_hover: self.canvas,
            toggle_thumb: self.text,
            field_label: self.text,
            field_highlight: self.text,
            best_segment_selected: self.highlight_text,
            field_highlight_invalid: self.text,
            text_selection: self.highlight,
            unfocused_selection: self.highlight,
            color_button_outline: self.text,
            color_button_border: self.text,
            color_button_hover_border: self.text,
            color_button_pressed_border: self.text,
            color_picker_shadow: Color::TRANSPARENT,
            // These describe the color being edited, not application chrome.
            checker_light: Color::WHITE,
            checker_dark: Color::from_rgb(160, 160, 160),
            slider_knob: Color::WHITE,
            cursor_outline: Color::BLACK,
        }
    }
}
