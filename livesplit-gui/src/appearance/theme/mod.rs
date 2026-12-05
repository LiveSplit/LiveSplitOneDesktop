//! Immutable palettes and appearance-specific factories for GUI style data.
//!
//! An explicit Appearance supplies every color used by its factories, including
//! composed styles. Constructed styles retain those values; their owner chooses
//! when to rebuild them. This module owns neither preference selection, concrete
//! controls nor drawing. Callers choose styles explicitly; neither style defaults
//! nor a process-current palette can select an appearance on their behalf.
//!
//! Independent owners can construct differently styled controls in one process:
//! ```
//! use livesplit_gui::{theme::Appearance, widgets::Table};
//! let _dark: Table<()> = Table::with_style(Appearance::Dark.table_style());
//! let _light: Table<()> = Table::with_style(Appearance::Light.table_style());
//! ```
//! Construction requires a supplied style:
//! ```compile_fail
//! use livesplit_gui::widgets::Table;
//! let table: Table<()> = Table::new();
//! ```

mod caret;
mod contrast;
mod live;
mod motion;
mod text_scale;

use crate::{
    appearance::styles::{
        ButtonColors, ButtonStyle, CardStyle, ColorPickerColors, ColorPickerStyle, DropdownColors,
        DropdownStyle, Insets, LinkColors, LinkStyle, MarkdownStyle, PanelStyle,
        SegmentedControlColors, SegmentedControlStyle, SelectableListColors, SelectableListStyle,
        SliderStyle, TableColumn, TableStyle, TextBlockAlign, TextBlockStyle, TextInputCaret,
        TextInputColors, TextInputContent, TextInputStyle, ToggleColors, ToggleStyle, TooltipDelay,
        TooltipStyle,
    },
    graphics::{Color, Point, Size},
};
pub use caret::CaretWidth;
pub use contrast::{Contrast, ContrastColors};
pub use live::{AppearanceHandle, LiveAppearance};
pub use motion::Motion;
use std::time::Duration;
pub use text_scale::TextScale;

#[cfg(test)]
mod tests;

pub const FONT_FAMILIES: &[&str] = &["Fira Sans", "sans-serif"];

pub const FONT_SIZE_HIDDEN: f32 = 0.0;
pub const FONT_SIZE_UTILITY: f32 = 12.0;
pub const FONT_SIZE_MUTED: f32 = 13.0;
pub const FONT_SIZE_BODY: f32 = 14.0;
pub const FONT_SIZE_CONTROL: f32 = 15.0;
pub const FONT_SIZE_MENU: f32 = 16.0;
pub const FONT_SIZE_TEXT_BOX: f32 = 18.0;
/// Section headings and Markdown H1 share this logical-pixel size.
pub const FONT_SIZE_HEADING: f32 = 22.0;
pub const FONT_SIZE_WINDOW_TITLE: f32 = 24.0;

pub const COMPACT_CONTROL_RADIUS: f32 = 5.0;
pub const COMPACT_CONTROL_BORDER_WIDTH: f32 = 1.0;
/// Shared logical-pixel thickness for keyboard focus. A control keeps its own
/// silhouette and state colors; compact or transparent actions inherit this
/// metric rather than inventing a separate focus treatment.
pub const FOCUS_BORDER_WIDTH: f32 = 2.0;

/// Logical size of the toggle track this GUI paints itself, used wherever no
/// native switch replaces it.
const RETAINED_TOGGLE_TRACK: Size = Size::new(46.0, 24.0);
/// Logical space on each side of a compact icon action's glyph. Four pixels
/// leave the shared two-pixel focus stroke clear of the icon without making a
/// small action as wide as an ordinary text button.
pub const COMPACT_ICON_PADDING: f32 = 4.0;
/// Logical glyph size for compact navigation and hotkey actions.
pub const COMPACT_ICON_SIZE: f32 = 20.0;
/// Logical-pixel stroke for compact action icons, independent of view-box scale.
pub const COMPACT_ICON_STROKE_WIDTH: f32 = 2.5;
pub const COMPACT_CONTROL_MIN_HEIGHT: f32 = 40.0;
/// The narrowest a text button styled by `Appearance::button_style` gets, in
/// logical pixels, so that short labels still make a comfortably sized target
/// and buttons in a row with short labels share one width instead of
/// shrinking to their text. Dialog buttons use their own, smaller minimum.
pub const COMPACT_BUTTON_MIN_WIDTH: f32 = 132.0;
pub const COMPACT_DROPDOWN_MIN_HEIGHT: f32 = 30.0;
pub const COMPACT_CONTROL_PADDING_X: f32 = 8.0;
pub const COMPACT_CONTROL_PADDING_Y: f32 = 5.0;

// Logical pixels for the compact two-column grid's border and cell
// spacing. Outer padding separates content from the border; inner padding forms
// the column gutter. Vertical padding and row/column bounds remain independent.
const TABLE_BORDER_WIDTH: f32 = 1.0;
const TABLE_CELL_OUTER_PADDING: f32 = 8.0;
const TABLE_CELL_INNER_PADDING: f32 = 4.0;
const TABLE_CELL_VERTICAL_PADDING: f32 = 4.0;
const TABLE_MIN_ROW_HEIGHT: f32 = 30.0;
const TABLE_RIGHT_COLUMN_WIDTH: f32 = 300.0;

// Logical pixels: keep list bodies close to surrounding paragraphs while
// reserving a gutter for bullets and ordinary two-digit numbered markers.
const MARKDOWN_LIST_INDENT: f32 = 24.0;
const MARKDOWN_LIST_MARKER_GAP: f32 = 6.0;

/// A resolved control-style snapshot, independent of native-window theme policy.
///
/// Color and style methods are pure: they neither observe preferences or the OS
/// nor allocate or retain a current instance. Font sizes resolve in logical pixels;
/// constructed styles remain snapshots when a caller selects another appearance.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Appearance {
    base: BaseAppearance,
    motion: Motion,
    contrast: Contrast,
    caret_width: CaretWidth,
    text_scale: TextScale,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum BaseAppearance {
    #[default]
    Dark,
    Light,
}

/// How a list or popup row is highlighted. Hover and selection share the
/// system highlight in high contrast, but use different fills otherwise.
#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) enum RowHighlight {
    Hover,
    Selection,
}

#[derive(Clone, Copy)]
pub(crate) struct ThemePalette {
    text: Color,
    selected_text: Color,
    muted_text: Color,
    /// Unavailable entries. Unlike muted secondary text, which must stay
    /// comfortably readable, this has to read as clearly inactive next to
    /// ordinary text in both themes.
    disabled_text: Color,
    link_text: Color,
    link_hover_text: Color,
    placeholder_text: Color,
    border: Color,
    focus_border: Color,
    subtle_border: Color,
    panel_background: Color,
    panel_fill: Color,
    input_fill: Color,
    dark_row: Color,
    light_row: Color,
    hover_row: Color,
    selected_row_top: Color,
    selected_row_bottom: Color,
    selected_row_hover_top: Color,
    selected_row_hover_bottom: Color,
    button_fill_top: Color,
    button_fill_bottom: Color,
    button_hover_fill_top: Color,
    button_hover_fill_bottom: Color,
    button_pressed_fill_top: Color,
    button_pressed_fill_bottom: Color,
    button_disabled_fill: Color,
    button_disabled_text: Color,
    scrollbar_thumb: Color,
    scrollbar_thumb_hover: Color,
    dropdown_hover_fill: Color,
    dropdown_pressed_fill: Color,
    dropdown_popup_fill: Color,
    dropdown_popup_border: Color,
    dropdown_popup_shadow: Color,
    panel_shadow: Color,
    card_shadow: Color,
    tooltip_shadow: Color,
    toggle_track_off: Color,
    toggle_track_on: Color,
    toggle_track_hover: Color,
    toggle_thumb: Color,
    field_label: Color,
    field_highlight: Color,
    best_segment_selected: Color,
    field_highlight_invalid: Color,
    text_selection: Color,
    unfocused_selection: Color,
    color_button_outline: Color,
    color_button_border: Color,
    color_button_hover_border: Color,
    color_button_pressed_border: Color,
    color_picker_shadow: Color,
    checker_light: Color,
    checker_dark: Color,
    slider_knob: Color,
    cursor_outline: Color,
}

const fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color::from_rgb(r, g, b)
}

const fn argb(a: u8, r: u8, g: u8, b: u8) -> Color {
    Color::from_argb(a, r, g, b)
}

static DARK_PALETTE: ThemePalette = ThemePalette {
    text: rgb(238, 238, 238),
    selected_text: rgb(255, 255, 255),
    muted_text: argb(178, 238, 238, 238),
    // Dark muted text already differs clearly from ordinary text.
    disabled_text: argb(178, 238, 238, 238),
    // Matches the LiveSplit One web accent for interactive links.
    link_text: rgb(86, 176, 255),
    link_hover_text: rgb(86, 176, 255),
    placeholder_text: argb(170, 238, 238, 238),
    border: rgb(64, 64, 64),
    focus_border: rgb(176, 176, 176),
    subtle_border: argb(64, 255, 255, 255),
    panel_background: rgb(23, 23, 23),
    panel_fill: rgb(26, 26, 26),
    input_fill: rgb(11, 11, 12),
    dark_row: rgb(11, 11, 11),
    light_row: rgb(18, 18, 18),
    hover_row: rgb(64, 64, 64),
    selected_row_top: rgb(51, 115, 244),
    selected_row_bottom: rgb(21, 53, 116),
    selected_row_hover_top: rgb(107, 161, 247),
    selected_row_hover_bottom: rgb(35, 81, 172),
    button_fill_top: rgb(28, 28, 28),
    button_fill_bottom: rgb(18, 18, 18),
    button_hover_fill_top: rgb(36, 36, 36),
    button_hover_fill_bottom: rgb(23, 23, 23),
    button_pressed_fill_top: rgb(33, 33, 33),
    button_pressed_fill_bottom: rgb(59, 59, 59),
    button_disabled_fill: rgb(34, 34, 34),
    button_disabled_text: rgb(102, 102, 102),
    scrollbar_thumb: rgb(48, 48, 48),
    scrollbar_thumb_hover: rgb(88, 88, 88),
    dropdown_hover_fill: rgb(17, 17, 19),
    dropdown_pressed_fill: rgb(8, 8, 9),
    dropdown_popup_fill: rgb(16, 16, 18),
    dropdown_popup_border: rgb(64, 64, 64),
    dropdown_popup_shadow: argb(32, 0, 0, 0),
    panel_shadow: argb(24, 0, 0, 0),
    card_shadow: argb(18, 0, 0, 0),
    tooltip_shadow: argb(48, 0, 0, 0),
    toggle_track_off: argb(32, 255, 255, 255),
    toggle_track_on: argb(96, 255, 255, 255),
    toggle_track_hover: argb(64, 255, 255, 255),
    toggle_thumb: rgb(255, 255, 255),
    field_label: rgb(191, 191, 191),
    field_highlight: rgb(255, 213, 0),
    best_segment_selected: rgb(255, 213, 0),
    field_highlight_invalid: rgb(255, 0, 0),
    text_selection: rgb(5, 57, 163),
    unfocused_selection: argb(120, 64, 64, 64),
    color_button_outline: argb(26, 0, 0, 0),
    color_button_border: Color::WHITE,
    color_button_hover_border: Color::WHITE,
    color_button_pressed_border: rgb(214, 214, 214),
    color_picker_shadow: argb(44, 0, 0, 0),
    checker_light: rgb(255, 255, 255),
    checker_dark: rgb(160, 160, 160),
    slider_knob: rgb(255, 255, 255),
    cursor_outline: Color::BLACK,
};

static LIGHT_PALETTE: ThemePalette = ThemePalette {
    text: rgb(32, 39, 51),
    selected_text: rgb(255, 255, 255),
    muted_text: rgb(58, 71, 92),
    // Light muted text is nearly as dark as ordinary text, so disabled entries
    // share the disabled button label gray instead.
    disabled_text: rgb(138, 144, 151),
    // Match the web palette; its hover affordance changes decoration, not color.
    link_text: rgb(10, 88, 202),
    link_hover_text: rgb(10, 88, 202),
    placeholder_text: argb(170, 32, 39, 51),
    border: rgb(184, 188, 194),
    focus_border: rgb(43, 52, 66),
    subtle_border: rgb(142, 153, 170),
    panel_background: rgb(238, 241, 246),
    panel_fill: rgb(228, 232, 239),
    input_fill: rgb(245, 247, 251),
    dark_row: rgb(217, 224, 234),
    light_row: rgb(231, 237, 245),
    hover_row: rgb(195, 206, 221),
    selected_row_top: rgb(75, 123, 225),
    selected_row_bottom: rgb(47, 95, 202),
    selected_row_hover_top: rgb(86, 136, 234),
    selected_row_hover_bottom: rgb(55, 105, 211),
    button_fill_top: rgb(245, 247, 251),
    button_fill_bottom: rgb(219, 226, 236),
    button_hover_fill_top: rgb(255, 255, 255),
    button_hover_fill_bottom: rgb(232, 238, 247),
    button_pressed_fill_top: rgb(207, 213, 221),
    button_pressed_fill_bottom: rgb(180, 188, 200),
    button_disabled_fill: rgb(229, 232, 237),
    button_disabled_text: rgb(138, 144, 151),
    scrollbar_thumb: rgb(188, 196, 209),
    scrollbar_thumb_hover: rgb(132, 144, 162),
    dropdown_hover_fill: rgb(255, 255, 255),
    dropdown_pressed_fill: rgb(219, 226, 236),
    dropdown_popup_fill: rgb(245, 247, 251),
    dropdown_popup_border: rgb(184, 188, 194),
    dropdown_popup_shadow: argb(28, 43, 52, 66),
    panel_shadow: argb(22, 43, 52, 66),
    card_shadow: argb(18, 43, 52, 66),
    tooltip_shadow: argb(32, 43, 52, 66),
    toggle_track_off: rgb(156, 168, 186),
    toggle_track_on: rgb(61, 116, 224),
    toggle_track_hover: rgb(143, 157, 177),
    toggle_thumb: rgb(255, 255, 255),
    field_label: rgb(95, 109, 131),
    field_highlight: rgb(210, 148, 0),
    best_segment_selected: rgb(255, 213, 0),
    field_highlight_invalid: rgb(179, 38, 30),
    text_selection: rgb(115, 152, 231),
    unfocused_selection: argb(90, 142, 153, 170),
    color_button_outline: argb(18, 43, 52, 66),
    color_button_border: argb(64, 43, 52, 66),
    color_button_hover_border: rgb(43, 52, 66),
    color_button_pressed_border: rgb(95, 109, 131),
    color_picker_shadow: argb(34, 43, 52, 66),
    checker_light: rgb(255, 255, 255),
    checker_dark: rgb(176, 184, 197),
    slider_knob: rgb(255, 255, 255),
    cursor_outline: rgb(32, 39, 51),
};

fn dark_palette() -> &'static ThemePalette {
    &DARK_PALETTE
}

fn light_palette() -> &'static ThemePalette {
    &LIGHT_PALETTE
}

impl Appearance {
    // Preserve the established named presets while allowing orthogonal system
    // preferences in a value snapshot; existing callers need no API migration.
    #[allow(non_upper_case_globals)]
    pub const Dark: Self = Self {
        base: BaseAppearance::Dark,
        motion: Motion::Full,
        contrast: Contrast::Standard,
        caret_width: CaretWidth::DEFAULT,
        text_scale: TextScale::DEFAULT,
    };

    // Keep the same spelling as the established Dark preset above.
    #[allow(non_upper_case_globals)]
    pub const Light: Self = Self {
        base: BaseAppearance::Light,
        motion: Motion::Full,
        contrast: Contrast::Standard,
        caret_width: CaretWidth::DEFAULT,
        text_scale: TextScale::DEFAULT,
    };

    /// Override decorative motion without changing colors or layout metrics.
    pub fn with_motion(mut self, motion: Motion) -> Self {
        self.motion = motion;
        self
    }

    /// Apply system contrast without modifying the underlying color selection.
    pub fn with_contrast(mut self, contrast: Contrast) -> Self {
        self.contrast = contrast;
        self
    }

    /// Apply the system text preference independently of color and monitor DPI.
    pub fn with_text_scale(mut self, scale: TextScale) -> Self {
        self.text_scale = scale;
        self
    }

    /// Resolve text and the bounds of controls with a fixed line count.
    pub fn text_scale(self) -> TextScale {
        self.text_scale
    }

    /// Apply preferred caret thickness without changing control sizes or colors.
    pub fn with_caret_width(mut self, width: CaretWidth) -> Self {
        self.caret_width = width;
        self
    }

    /// The resolved logical-pixel caret width, independent of monitor scaling.
    pub fn caret_width(self) -> CaretWidth {
        self.caret_width
    }

    /// Whether controls need opaque, matched high-contrast color roles.
    pub fn has_high_contrast(self) -> bool {
        self.contrast != Contrast::Standard
    }

    fn contrast_colors(self) -> Option<ContrastColors> {
        match self.contrast {
            Contrast::Standard => None,
            Contrast::Increased => Some(match self.base {
                BaseAppearance::Dark => contrast::INCREASED_DARK,
                BaseAppearance::Light => contrast::INCREASED_LIGHT,
            }),
            Contrast::Forced(colors) => Some(colors),
        }
    }

    fn palette(self) -> ThemePalette {
        if let Some(colors) = self.contrast_colors() {
            return colors.palette();
        }

        match self.base {
            BaseAppearance::Dark => *dark_palette(),
            BaseAppearance::Light => *light_palette(),
        }
    }

    pub fn text_color(self) -> Color {
        self.palette().text
    }

    pub fn selected_text_color(self) -> Color {
        self.palette().selected_text
    }

    pub fn muted_text_color(self) -> Color {
        self.palette().muted_text
    }

    /// Labels of unavailable entries, such as disabled menu actions. Unlike
    /// [`Self::muted_text_color`], it must read as clearly inactive next to
    /// ordinary text over the panel fill. The color may be translucent (the
    /// standard dark palette is), so paint it directly over the panel rather
    /// than comparing its channels. Increased and forced contrast use their
    /// opaque disabled text color, the same one disabled buttons use.
    pub fn disabled_text_color(self) -> Color {
        self.palette().disabled_text
    }

    pub fn link_text_color(self) -> Color {
        self.palette().link_text
    }

    pub fn link_hover_text_color(self) -> Color {
        self.palette().link_hover_text
    }

    pub fn placeholder_text_color(self) -> Color {
        self.palette().placeholder_text
    }

    pub fn border_color(self) -> Color {
        self.palette().border
    }

    pub fn focus_border_color(self) -> Color {
        self.palette().focus_border
    }

    pub fn subtle_border_color(self) -> Color {
        self.palette().subtle_border
    }

    pub fn panel_background_color(self) -> Color {
        self.palette().panel_background
    }

    pub fn panel_fill_color(self) -> Color {
        self.palette().panel_fill
    }

    pub fn input_fill_color(self) -> Color {
        self.palette().input_fill
    }

    pub fn dark_row_color(self) -> Color {
        self.palette().dark_row
    }

    pub fn light_row_color(self) -> Color {
        self.palette().light_row
    }

    pub fn hover_row_color(self) -> Color {
        self.palette().hover_row
    }

    /// Resolve the fill and its matching foreground together. The normal text
    /// in a light theme is too dark for the blue keyboard-selection fill.
    pub(crate) fn row_highlight_colors(self, highlight: RowHighlight) -> (Color, Color) {
        let palette = self.palette();
        if highlight == RowHighlight::Selection || self.has_high_contrast() {
            (palette.selected_row_top, palette.selected_text)
        } else {
            (palette.hover_row, palette.text)
        }
    }

    pub fn selected_row_top_color(self) -> Color {
        self.palette().selected_row_top
    }

    pub fn selected_row_bottom_color(self) -> Color {
        self.palette().selected_row_bottom
    }

    pub fn selected_row_hover_top_color(self) -> Color {
        self.palette().selected_row_hover_top
    }

    pub fn selected_row_hover_bottom_color(self) -> Color {
        self.palette().selected_row_hover_bottom
    }

    pub fn best_segment_color(self) -> Color {
        self.palette().field_highlight
    }

    pub fn best_segment_selected_color(self) -> Color {
        self.palette().best_segment_selected
    }

    pub fn button_fill_top_color(self) -> Color {
        self.palette().button_fill_top
    }

    pub fn button_fill_bottom_color(self) -> Color {
        self.palette().button_fill_bottom
    }

    pub fn button_hover_fill_top_color(self) -> Color {
        self.palette().button_hover_fill_top
    }

    pub fn button_hover_fill_bottom_color(self) -> Color {
        self.palette().button_hover_fill_bottom
    }

    pub fn button_pressed_fill_top_color(self) -> Color {
        self.palette().button_pressed_fill_top
    }

    pub fn button_pressed_fill_bottom_color(self) -> Color {
        self.palette().button_pressed_fill_bottom
    }

    pub fn button_disabled_fill_color(self) -> Color {
        self.palette().button_disabled_fill
    }

    pub fn button_disabled_text_color(self) -> Color {
        self.palette().button_disabled_text
    }

    pub fn segmented_fill_top_color(self) -> Color {
        self.palette().button_fill_top
    }

    pub fn segmented_fill_bottom_color(self) -> Color {
        self.palette().button_fill_bottom
    }

    pub fn segmented_hover_top_color(self) -> Color {
        self.palette().button_hover_fill_top
    }

    pub fn segmented_hover_bottom_color(self) -> Color {
        self.palette().button_hover_fill_bottom
    }

    pub fn segmented_selected_top_color(self) -> Color {
        self.palette().button_pressed_fill_top
    }

    pub fn segmented_selected_bottom_color(self) -> Color {
        self.palette().button_pressed_fill_bottom
    }

    /// Capture alternating row fills and grid metrics from one resolved choice.
    /// The table retains these values until its owner reconstructs it; layout
    /// and painting never need to select or observe an appearance themselves.
    pub fn table_style(self) -> TableStyle {
        TableStyle {
            odd_fill: self.light_row_color(),
            even_fill: self.dark_row_color(),
            border: self.border_color(),
            border_width: TABLE_BORDER_WIDTH,
            left_cell_padding: Insets {
                left: TABLE_CELL_OUTER_PADDING,
                right: TABLE_CELL_INNER_PADDING,
                top: TABLE_CELL_VERTICAL_PADDING,
                bottom: TABLE_CELL_VERTICAL_PADDING,
            },
            right_cell_padding: Insets {
                left: TABLE_CELL_INNER_PADDING,
                right: TABLE_CELL_OUTER_PADDING,
                top: TABLE_CELL_VERTICAL_PADDING,
                bottom: TABLE_CELL_VERTICAL_PADDING,
            },
            min_row_height: TABLE_MIN_ROW_HEIGHT,
            constrained_column: TableColumn::Right(TABLE_RIGHT_COLUMN_WIDTH),
        }
    }

    pub(crate) fn panel_style_with_wheel(self, wheel_glides: bool) -> PanelStyle {
        let palette = self.palette();
        PanelStyle {
            background: self.panel_background_color(),
            fill: self.panel_fill_color(),
            shadow: palette.panel_shadow,
            viewport_padding: 28.0,
            content_padding: Insets::all(22.0),
            border_radius: 8.0,
            shadow_offset: Point::new(0.0, 6.0),
            scrollbar_track: self.panel_background_color(),
            scrollbar_thumb: palette.scrollbar_thumb,
            scrollbar_thumb_hover: palette.scrollbar_thumb_hover,
            scrollbar_width: 10.0,
            scrollbar_margin: 8.0,
            scrollbar_radius: 999.0,
            scrollbar_min_thumb_height: 40.0,
            wheel_glide: self.wheel_glide(wheel_glides),
            keyboard_glide: self.motion == Motion::Full,
        }
    }

    /// Whether scroll containers glide wheel notches: where the platform does,
    /// unless the user prefers reduced motion.
    pub(crate) fn wheel_glide(self, wheel_glides: bool) -> bool {
        wheel_glides && self.motion == Motion::Full
    }

    pub(crate) fn dialog_scroll_style_with_wheel(self, wheel_glides: bool) -> PanelStyle {
        PanelStyle {
            background: self.panel_background_color(),
            fill: self.panel_background_color(),
            shadow: Color::TRANSPARENT,
            viewport_padding: 0.0,
            // The footer supplies the gap above its buttons. At the end of
            // the scroll range the last row should meet that footer directly.
            content_padding: Insets {
                bottom: 0.0,
                ..Insets::all(20.0)
            },
            border_radius: 0.0,
            shadow_offset: Point::new(0.0, 0.0),
            scrollbar_margin: 0.0,
            ..self.panel_style_with_wheel(wheel_glides)
        }
    }

    pub fn card_style(self) -> CardStyle {
        let palette = self.palette();
        CardStyle {
            fill: self.panel_fill_color(),
            border: self.border_color(),
            shadow: palette.card_shadow,
            border_radius: 6.0,
            border_width: 1.0,
            padding: Insets::all(14.0),
            shadow_offset: Point::new(0.0, 4.0),
        }
    }

    pub fn dialog_footer_style(self) -> CardStyle {
        CardStyle {
            fill: self.panel_background_color(),
            border: Color::TRANSPARENT,
            shadow: Color::TRANSPARENT,
            border_radius: 0.0,
            border_width: 0.0,
            padding: Insets::symmetric(20.0, 16.0),
            shadow_offset: Point::new(0.0, 0.0),
        }
    }

    pub fn button_style(self) -> ButtonStyle {
        let text = self
            .contrast_colors()
            .map_or_else(|| self.text_color(), |colors| colors.button_text);
        ButtonStyle {
            font_size: self.text_scale.apply(FONT_SIZE_CONTROL),
            padding_x: COMPACT_CONTROL_PADDING_X,
            padding_y: COMPACT_CONTROL_PADDING_Y,
            border_radius: COMPACT_CONTROL_RADIUS,
            border_width: COMPACT_CONTROL_BORDER_WIDTH,
            focused_border_width: FOCUS_BORDER_WIDTH,
            focus_outset: 0.0,
            min_width: COMPACT_BUTTON_MIN_WIDTH,
            min_height: COMPACT_CONTROL_MIN_HEIGHT,
            font_families: FONT_FAMILIES,
            colors: ButtonColors {
                fill_top: self.button_fill_top_color(),
                fill_bottom: self.button_fill_bottom_color(),
                hover_fill_top: self.button_hover_fill_top_color(),
                hover_fill_bottom: self.button_hover_fill_bottom_color(),
                pressed_fill_top: self.button_pressed_fill_top_color(),
                pressed_fill_bottom: self.button_pressed_fill_bottom_color(),
                disabled_fill_top: self.button_disabled_fill_color(),
                disabled_fill_bottom: self.button_disabled_fill_color(),
                border: self.border_color(),
                focused_border: self.focus_border_color(),
                text,
                hover_text: if self.has_high_contrast() {
                    self.selected_text_color()
                } else {
                    text
                },
                pressed_text: if self.has_high_contrast() {
                    self.selected_text_color()
                } else {
                    text
                },
                disabled_text: self.button_disabled_text_color(),
            },
        }
    }

    pub fn dialog_button_style(self) -> ButtonStyle {
        let mut style = self.button_style();
        style.padding_x = 14.0;
        style.padding_y = 4.0;
        style.min_width = 88.0;
        style.min_height = 32.0;
        style
    }

    pub fn link_style(self) -> LinkStyle {
        LinkStyle {
            font_size: self.text_scale.apply(FONT_SIZE_CONTROL),
            padding_x: 2.0,
            padding_y: 1.0,
            border_radius: COMPACT_CONTROL_RADIUS,
            focused_border_width: FOCUS_BORDER_WIDTH,
            min_width: 0.0,
            min_height: 0.0,
            font_families: FONT_FAMILIES,
            colors: LinkColors {
                text: self.link_text_color(),
                hover_text: self.link_hover_text_color(),
                disabled_text: self.button_disabled_text_color(),
                focused_border: self.focus_border_color(),
            },
        }
    }

    /// Markdown keeps ordinary body/link colors, including high-contrast policy.
    pub fn markdown_style(self) -> MarkdownStyle {
        MarkdownStyle {
            body: self.body_text_style(),
            link: self.link_style(),
            tooltip: self.tooltip_style(),
            selection: self.palette().text_selection,
            unfocused_selection: self.palette().unfocused_selection,
            // H1 matches settings sections. Lower levels scale from the same
            // constant, so changing body typography cannot inflate headings.
            heading_sizes: [1.0, 0.9, 0.8, 0.75, 0.7, 0.65]
                .map(|scale| self.text_scale.apply(FONT_SIZE_HEADING * scale)),
            code_background: self.input_fill_color(),
            border: self.border_color(),
            code_families: &["Cascadia Mono", "Menlo", "DejaVu Sans Mono", "monospace"],
            // Logical pixels: paragraph separation, nesting and a bounded image
            // viewport keep long community-authored rules readable when narrow.
            block_spacing: 10.0,
            indent: 16.0,
            list_indent: MARKDOWN_LIST_INDENT,
            marker_gap: MARKDOWN_LIST_MARKER_GAP,
            image_max_height: 360.0,
        }
    }

    pub fn icon_button_style(self) -> ButtonStyle {
        ButtonStyle {
            min_width: 40.0,
            ..self.button_style()
        }
    }

    pub(crate) fn dropdown_style_with_wheel(self, wheel_glides: bool) -> DropdownStyle {
        let palette = self.palette();
        let (hover_fill, hover_text) = self.row_highlight_colors(RowHighlight::Hover);
        let (selected_fill, selected_text) = self.row_highlight_colors(RowHighlight::Selection);
        DropdownStyle {
            font_size: self.text_scale.apply(FONT_SIZE_CONTROL),
            font_families: FONT_FAMILIES,
            padding_x: 10.0,
            padding_y: 6.0,
            border_radius: COMPACT_CONTROL_RADIUS,
            border_width: COMPACT_CONTROL_BORDER_WIDTH,
            focused_border_width: FOCUS_BORDER_WIDTH,
            min_width: 180.0,
            min_height: COMPACT_DROPDOWN_MIN_HEIGHT,
            indicator_size: 10.0,
            indicator_gap: 10.0,
            indicator_stroke_width: 2.0,
            popup_border_radius: 6.0,
            popup_border_width: 1.0,
            popup_item_height: self.text_scale.control_extent(30.0),
            popup_item_padding_x: 10.0,
            popup_shadow: palette.dropdown_popup_shadow,
            popup_shadow_offset: Point::new(0.0, 4.0),
            wheel_glide: self.wheel_glide(wheel_glides),
            colors: DropdownColors {
                fill: self.input_fill_color(),
                hover_fill: palette.dropdown_hover_fill,
                pressed_fill: palette.dropdown_pressed_fill,
                border: self.subtle_border_color(),
                focused_border: self.focus_border_color(),
                text: self.text_color(),
                disabled_text: self.disabled_text_color(),
                placeholder: self.text_color(),
                indicator: self.text_color(),
                popup_fill: palette.dropdown_popup_fill,
                popup_border: palette.dropdown_popup_border,
                popup_hover_fill: hover_fill,
                popup_hover_text: hover_text,
                popup_selected_fill: selected_fill,
                popup_selected_text: selected_text,
            },
        }
    }

    pub fn slider_style(self) -> SliderStyle {
        let palette = self.palette();
        SliderStyle {
            // Reserve room for three digits and the localized percent suffix.
            // Their width changes with type size, while the rail stays narrow.
            readout_width: self.text_scale.apply(48.0),
            min_height: self.text_scale.control_extent(30.0),
            track: palette.toggle_track_off,
            filled: palette.toggle_track_on,
            thumb: palette.slider_knob,
            border: self.border_color(),
            focus: self.focus_border_color(),
            text: self.text_color(),
            font_size: self.text_scale.apply(FONT_SIZE_CONTROL),
            font_families: FONT_FAMILIES,
        }
    }

    pub(crate) fn toggle_style_with_track(self, native_track: Option<Size>) -> ToggleStyle {
        let palette = self.palette();
        // Where the platform draws a native switch over the track, reserve its
        // exact size so the label and row layout match the real control.
        let track = native_track.unwrap_or(RETAINED_TOGGLE_TRACK);
        ToggleStyle {
            // Milliseconds for the ordinary switch slide; reduced motion snaps
            // to the same state and therefore creates no animation frame demand.
            animation_duration: self.motion.duration(Duration::from_millis(140)),
            font_size: self.text_scale.apply(FONT_SIZE_CONTROL),
            font_families: FONT_FAMILIES,
            label_gap: 12.0,
            track_width: track.width,
            track_height: track.height,
            border_width: 1.0,
            focused_border_width: FOCUS_BORDER_WIDTH,
            thumb_inset: 3.0,
            colors: ToggleColors {
                track_off: palette.toggle_track_off,
                track_on: palette.toggle_track_on,
                track_hover: palette.toggle_track_hover,
                border: if self.has_high_contrast() {
                    self.border_color()
                } else {
                    argb(0, 0, 0, 0)
                },
                focused_border: self.focus_border_color(),
                thumb: palette.toggle_thumb,
                label: self.text_color(),
            },
        }
    }

    pub fn text_input_style(self, text_font_size: f32) -> TextInputStyle {
        let palette = self.palette();
        TextInputStyle {
            label_font_size: self.text_scale.apply(FONT_SIZE_BODY),
            text_font_size: self.text_scale.apply(text_font_size),
            padding_x: 10.0,
            padding_y: 8.0,
            border_radius: COMPACT_CONTROL_RADIUS,
            border_width: 1.0,
            focused_border_width: FOCUS_BORDER_WIDTH,
            line_height_factor: 1.3,
            caret_width: self.caret_width.logical_pixels(),
            single_line_layout_width: 100_000.0,
            single_line_scroll_padding: 8.0,
            content: TextInputContent::Text,
            reserve_trailing_text_space: true,
            trailing_text_gap: 6.0,
            font_families: FONT_FAMILIES,
            invalid: false,
            caret: TextInputCaret::Platform,
            colors: TextInputColors {
                fill: self.input_fill_color(),
                border: self.subtle_border_color(),
                focused_border: self.focus_border_color(),
                invalid_border: palette.field_highlight_invalid,
                label: palette.field_label,
                text: self.text_color(),
                invalid_text: palette.field_highlight_invalid,
                placeholder: self.placeholder_text_color(),
                selection: palette.text_selection,
                unfocused_selection: palette.unfocused_selection,
                selected_text: self
                    .has_high_contrast()
                    .then_some(self.selected_text_color()),
                preedit_text: self.text_color(),
                preedit_background: palette.field_highlight,
            },
        }
    }

    pub fn heading_text_style(self, font_size: f32) -> TextBlockStyle {
        TextBlockStyle {
            font_size: self.text_scale.apply(font_size),
            font_families: FONT_FAMILIES,
            color: self.text_color(),
            italic_hint: false,
            bold_hint: false,
            wrap: self.text_scale.is_enlarged(),
            align: TextBlockAlign::Start,
        }
    }

    pub fn body_text_style(self) -> TextBlockStyle {
        TextBlockStyle {
            font_size: self.text_scale.apply(FONT_SIZE_BODY),
            font_families: FONT_FAMILIES,
            color: self.text_color(),
            italic_hint: false,
            bold_hint: false,
            wrap: true,
            align: TextBlockAlign::Start,
        }
    }

    /// Compact notices keep their existing line lengths while using the same
    /// foreground as the rest of the dialog.
    pub fn small_body_text_style(self) -> TextBlockStyle {
        TextBlockStyle {
            font_size: self.text_scale.apply(FONT_SIZE_MUTED),
            ..self.body_text_style()
        }
    }

    pub fn muted_text_style(self) -> TextBlockStyle {
        TextBlockStyle {
            color: self.muted_text_color(),
            ..self.small_body_text_style()
        }
    }

    pub fn segmented_control_style(self) -> SegmentedControlStyle {
        let button = self.button_style();
        SegmentedControlStyle {
            font_size: self.text_scale.apply(FONT_SIZE_CONTROL),
            font_families: FONT_FAMILIES,
            // Segments are drawn like the buttons they take their colors from,
            // so their labels keep the same distance from the edges.
            padding_x: button.padding_x,
            border_radius: COMPACT_CONTROL_RADIUS,
            bottom_border_radius: COMPACT_CONTROL_RADIUS,
            draw_bottom_border: true,
            border_width: 1.0,
            focused_border_width: FOCUS_BORDER_WIDTH,
            min_height: self.text_scale.control_extent(30.0),
            colors: SegmentedControlColors {
                fill_top: button.colors.fill_top,
                fill_bottom: button.colors.fill_bottom,
                hover_fill_top: if self.has_high_contrast() {
                    button.colors.fill_top
                } else {
                    button.colors.hover_fill_top
                },
                hover_fill_bottom: if self.has_high_contrast() {
                    button.colors.fill_bottom
                } else {
                    button.colors.hover_fill_bottom
                },
                selected_fill_top: button.colors.pressed_fill_top,
                selected_fill_bottom: button.colors.pressed_fill_bottom,
                border: button.colors.border,
                focused_border: button.colors.focused_border,
                text: button.colors.text,
                selected_text: button.colors.pressed_text,
            },
        }
    }

    pub fn selectable_list_style(self) -> SelectableListStyle {
        let palette = self.palette();
        let (hover_fill, hover_text) = self.row_highlight_colors(RowHighlight::Hover);
        let (selected_fill, selected_text) = self.row_highlight_colors(RowHighlight::Selection);
        SelectableListStyle {
            font_size: self.text_scale.apply(FONT_SIZE_CONTROL),
            font_families: FONT_FAMILIES,
            row_height: self.text_scale.control_extent(30.0),
            padding_x: 8.0,
            indent_width: 20.0,
            border_width: 1.0,
            focused_border_width: FOCUS_BORDER_WIDTH,
            border_radius: 0.0,
            colors: SelectableListColors {
                border: self.border_color(),
                focused_border: self.focus_border_color(),
                shadow: palette.dropdown_popup_shadow,
                odd_fill: self.light_row_color(),
                even_fill: self.dark_row_color(),
                hover_fill,
                hover_text: self.has_high_contrast().then_some(hover_text),
                selected_fill_top: selected_fill,
                selected_fill_bottom: self.selected_row_bottom_color(),
                selected_hover_fill_top: self.selected_row_hover_top_color(),
                selected_hover_fill_bottom: self.selected_row_hover_bottom_color(),
                text: self.text_color(),
                selected_text,
                placeholder_text: self.placeholder_text_color(),
            },
        }
    }

    pub fn tooltip_style(self) -> TooltipStyle {
        let palette = self.palette();
        TooltipStyle {
            delay: TooltipDelay::System,
            font_size: self.text_scale.apply(FONT_SIZE_BODY),
            font_families: FONT_FAMILIES,
            max_width: 280.0,
            padding_x: 12.0,
            padding_y: 10.0,
            offset_y: 8.0,
            border_radius: 12.0,
            border_width: 1.0,
            background: self.panel_fill_color(),
            border: self.border_color(),
            text: self.text_color(),
            shadow_color: palette.tooltip_shadow,
            shadow_offset: Point::new(0.0, 6.0),
        }
    }

    pub fn color_picker_style(self) -> ColorPickerStyle {
        let palette = self.palette();
        // Each of the four channel fields reserves two em for a three-digit
        // value. Only grow that text budget; padding, swatches and the mode
        // switch keep their design width on narrow, high-DPI screens.
        const CHANNEL_TEXT_WIDTH: f32 = 4.0 * 2.0 * FONT_SIZE_BODY;
        ColorPickerStyle {
            button_width: 42.0,
            button_height: COMPACT_DROPDOWN_MIN_HEIGHT,
            button_border_radius: COMPACT_CONTROL_RADIUS,
            button_border_width: 2.0,
            focused_border_width: FOCUS_BORDER_WIDTH,
            popup_width: 272.0 - CHANNEL_TEXT_WIDTH
                + self.text_scale.control_extent(CHANNEL_TEXT_WIDTH),
            popup_padding: 10.0,
            popup_border_radius: 16.0,
            popup_border_width: 1.0,
            popup_shadow: palette.color_picker_shadow,
            popup_shadow_offset: Point::new(0.0, 8.0),
            gradient_width: 225.0,
            gradient_height: 125.0,
            preview_size: 36.0,
            preview_tooltip: self.tooltip_style(),
            slider_height: 18.0,
            input_height: self.text_scale.control_extent(28.0),
            caption_font_size: self.text_scale.apply(FONT_SIZE_UTILITY),
            caption_height: self.text_scale.apply(FONT_SIZE_BODY),
            input_gap: 8.0,
            section_gap: 10.0,
            checker_size: 8.0,
            swatch_size: 20.0,
            swatch_gap: 12.0,
            // Match the web palette's border fade and short button travel.
            swatch_hover_duration: self.motion.duration(Duration::from_millis(250)),
            swatch_press_duration: self.motion.duration(Duration::from_millis(50)),
            colors: ColorPickerColors {
                button_outline: palette.color_button_outline,
                button_border: palette.color_button_border,
                button_hover_border: palette.color_button_hover_border,
                button_pressed_border: palette.color_button_pressed_border,
                button_focus_border: self.focus_border_color(),
                popup_fill: self.panel_fill_color(),
                popup_border: self.border_color(),
                text: self.text_color(),
                muted_text: self.muted_text_color(),
                input_fill: self.input_fill_color(),
                input_border: self.subtle_border_color(),
                input_focus_border: self.focus_border_color(),
                input_text: self.text_color(),
                invalid_input_text: palette.field_highlight_invalid,
                checker_light: palette.checker_light,
                checker_dark: palette.checker_dark,
                slider_knob: palette.slider_knob,
                slider_knob_border: self.panel_fill_color(),
                cursor_outline: palette.cursor_outline,
            },
        }
    }
}
