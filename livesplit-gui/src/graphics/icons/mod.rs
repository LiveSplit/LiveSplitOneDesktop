//! Vector icons, mostly from Lucide (see `../LICENSE-LUCIDE`).
//!
//! Each icon names its Lucide source or documents custom geometry and adaptations.
//! This module owns immutable catalog data and attribution, not widgets or parsing;
//! both catalog and renderer use the lower static geometry model.

pub(crate) mod geometry;
pub(crate) mod model;

use crate::graphics::icons::model::{IconDefinition, IconElement};

/// Lucide: `eye`.
pub const EYE_ICON: IconDefinition = IconDefinition::new(&[
    IconElement::path(
        "M2.062 12.348a1 1 0 0 1 0-.696 10.75 10.75 0 0 1 19.876 0 1 1 0 0 1 0 .696 10.75 10.75 0 0 1-19.876 0",
    ),
    IconElement::circle(12.0, 12.0, 3.0),
]);

/// Lucide: `eye-off`.
pub const EYE_OFF_ICON: IconDefinition = IconDefinition::new(&[
    IconElement::path(
        "M10.733 5.076a10.744 10.744 0 0 1 11.205 6.575 1 1 0 0 1 0 .696 10.747 10.747 0 0 1-1.444 2.49",
    ),
    IconElement::path("M14.084 14.158a3 3 0 0 1-4.242-4.242"),
    IconElement::path(
        "M17.479 17.499a10.75 10.75 0 0 1-15.417-5.151 1 1 0 0 1 0-.696 10.75 10.75 0 0 1 4.446-5.143",
    ),
    IconElement::path("m2 2 20 20"),
]);

/// Lucide: `external-link`.
pub const EXTERNAL_LINK_ICON: IconDefinition = IconDefinition::new(&[
    IconElement::path("M15 3h6v6"),
    IconElement::path("M10 14 21 3"),
    IconElement::path("M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6"),
]);

/// Lucide: `link`.
pub(crate) static LINK_ICON: IconDefinition = IconDefinition::new(&[
    IconElement::path("m11 6 1.5-1.5a5 5 0 0 1 8.415 3.51A5 5 0 0 1 19.5 11.5L18 13"),
    IconElement::path("m13 18-1.5 1.5a5 5 0 0 1-8.415-3.51A5 5 0 0 1 4.5 12.5L6 11"),
    IconElement::path("m9 15 6-6"),
]);

/// Lucide: `toggle-left`.
pub static TOGGLE_LEFT_ICON: IconDefinition = IconDefinition::new(&[
    IconElement::circle(9.0, 12.0, 3.0),
    IconElement::round_rect(2.0, 5.0, 20.0, 14.0, 7.0),
]);

/// Lucide: `toggle-right`.
pub static TOGGLE_RIGHT_ICON: IconDefinition = IconDefinition::new(&[
    IconElement::circle(15.0, 12.0, 3.0),
    IconElement::round_rect(2.0, 5.0, 20.0, 14.0, 7.0),
]);

/// Lucide: `chevrons-up-down`.
pub static CHEVRONS_UP_DOWN_ICON: IconDefinition = IconDefinition::new(&[
    IconElement::path("m7 15 5 5 5-5"),
    IconElement::path("m7 9 5-5 5 5"),
]);

/// Lucide: `chevrons-down-up`.
pub static CHEVRONS_DOWN_UP_ICON: IconDefinition = IconDefinition::new(&[
    IconElement::path("m7 20 5-5 5 5"),
    IconElement::path("m7 4 5 5 5-5"),
]);

/// Lucide: `plus`.
pub const PLUS_ICON: IconDefinition =
    IconDefinition::new(&[IconElement::path("M12 5v14"), IconElement::path("M5 12h14")]);

/// Checkmark for a completed action, on the same 24-unit grid as the copy glyph.
pub(crate) const CHECK_ICON: IconDefinition =
    IconDefinition::new(&[IconElement::path("M4 12l5 5L20 6")]);

/// Lucide: `copy`.
pub const COPY_ICON: IconDefinition = IconDefinition::new(&[
    IconElement::round_rect(8.0, 8.0, 14.0, 14.0, 2.0),
    IconElement::path("M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2"),
]);

/// Lucide: `scissors`.
pub(crate) const SCISSORS_ICON: IconDefinition = IconDefinition::new(&[
    IconElement::circle(6.0, 6.0, 3.0),
    IconElement::path("M8.12 8.12 12 12"),
    IconElement::path("M20 4 8.12 15.88"),
    IconElement::circle(6.0, 18.0, 3.0),
    IconElement::path("M14.8 14.8 20 20"),
]);

/// Lucide: `clipboard`.
pub(crate) const CLIPBOARD_ICON: IconDefinition = IconDefinition::new(&[
    IconElement::round_rect(8.0, 2.0, 8.0, 4.0, 1.0),
    IconElement::path("M16 4h2a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2h2"),
]);

/// Lucide: `trash`.
pub(crate) const TRASH_ICON: IconDefinition = IconDefinition::new(&[
    IconElement::path("M10 11v6"),
    IconElement::path("M14 11v6"),
    IconElement::path("M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6"),
    IconElement::path("M3 6h18"),
    IconElement::path("M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2"),
]);

/// Lucide: `square-dashed`.
pub(crate) const SQUARE_DASHED_ICON: IconDefinition = IconDefinition::new(&[
    IconElement::path("M5 3a2 2 0 0 0-2 2"),
    IconElement::path("M19 3a2 2 0 0 1 2 2"),
    IconElement::path("M21 19a2 2 0 0 1-2 2"),
    IconElement::path("M5 21a2 2 0 0 1-2-2"),
    IconElement::path("M9 3h1"),
    IconElement::path("M9 21h1"),
    IconElement::path("M14 3h1"),
    IconElement::path("M14 21h1"),
    IconElement::path("M3 9v1"),
    IconElement::path("M21 9v1"),
    IconElement::path("M3 14v1"),
    IconElement::path("M21 14v1"),
]);

/// Lucide: `arrow-up`.
pub const ARROW_UP_ICON: IconDefinition = IconDefinition::new(&[
    IconElement::path("m5 12 7-7 7 7"),
    IconElement::path("M12 19V5"),
]);

/// Lucide: `arrow-down`.
pub const ARROW_DOWN_ICON: IconDefinition = IconDefinition::new(&[
    IconElement::path("M12 5v14"),
    IconElement::path("m19 12-7 7-7-7"),
]);

/// Lucide: `arrow-right`.
pub const ARROW_RIGHT_ICON: IconDefinition = IconDefinition::new(&[
    IconElement::path("M5 12h14"),
    IconElement::path("m12 5 7 7-7 7"),
]);

/// Lucide: `arrow-left-right`.
pub const ARROW_LEFT_RIGHT_ICON: IconDefinition = IconDefinition::new(&[
    IconElement::path("M8 3 4 7l4 4"),
    IconElement::path("M4 7h16"),
    IconElement::path("m16 21 4-4-4-4"),
    IconElement::path("M20 17H4"),
]);

/// Lucide: `arrow-up-down`.
pub const ARROW_UP_DOWN_ICON: IconDefinition = IconDefinition::new(&[
    IconElement::path("m21 16-4 4-4-4"),
    IconElement::path("M17 20V4"),
    IconElement::path("m3 8 4-4 4 4"),
    IconElement::path("M7 4v16"),
]);

/// Lucide: `rotate-cw`.
pub const ROTATE_CW_ICON: IconDefinition = IconDefinition::new(&[
    IconElement::path("M21 12a9 9 0 1 1-9-9c2.52 0 4.93 1 6.74 2.74L21 8"),
    IconElement::path("M21 3v5h-5"),
]);

/// Lucide: `rotate-ccw`.
pub const ROTATE_CCW_ICON: IconDefinition = IconDefinition::new(&[
    IconElement::path("M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8"),
    IconElement::path("M3 3v5h5"),
]);

/// Lucide: `chevron-right`.
pub const CHEVRON_RIGHT_ICON: IconDefinition =
    IconDefinition::new(&[IconElement::path("m9 18 6-6-6-6")]);

/// Lucide: `chevron-down`.
pub const CHEVRON_DOWN_ICON: IconDefinition =
    IconDefinition::new(&[IconElement::path("m6 9 6 6 6-6")]);

/// Lucide: `x`.
pub const X_ICON: IconDefinition = IconDefinition::new(&[
    IconElement::path("M18 6 6 18"),
    IconElement::path("m6 6 12 12"),
]);

/// Lucide: `circle-x`.
pub const CIRCLE_X_ICON: IconDefinition = IconDefinition::new(&[
    IconElement::circle(12.0, 12.0, 10.0),
    IconElement::path("m15 9-6 6"),
    IconElement::path("m9 9 6 6"),
]);

/// Lucide: `circle-question-mark`.
pub const CIRCLE_QUESTION_MARK_ICON: IconDefinition = IconDefinition::new(&[
    IconElement::circle(12.0, 12.0, 10.0),
    IconElement::path("M9.09 9a3 3 0 0 1 5.83 1c0 2-3 3-3 3"),
    IconElement::path("M12 17h.01"),
]);

/// Lucide: `info`.
pub const INFO_ICON: IconDefinition = IconDefinition::new(&[
    IconElement::circle(12.0, 12.0, 10.0),
    IconElement::path("M12 16v-4"),
    IconElement::path("M12 8h.01"),
]);

/// Custom stop symbol (filled square).
pub const FILLED_SQUARE_ICON: IconDefinition =
    IconDefinition::new(&[IconElement::filled_rect(5.0, 5.0, 14.0, 14.0)]);

/// Lucide: `list`.
pub const LIST_ICON: IconDefinition = IconDefinition::new(&[
    IconElement::path("M3 5h.01"),
    IconElement::path("M3 12h.01"),
    IconElement::path("M3 19h.01"),
    IconElement::path("M8 5h13"),
    IconElement::path("M8 12h13"),
    IconElement::path("M8 19h13"),
]);

/// Lucide: `layers`.
pub const LAYERS_ICON: IconDefinition = IconDefinition::new(&[
    IconElement::path(
        "M12.83 2.18a2 2 0 0 0-1.66 0L2.6 6.08a1 1 0 0 0 0 1.83l8.58 3.91a2 2 0 0 0 1.66 0l8.58-3.9a1 1 0 0 0 0-1.83z",
    ),
    IconElement::path("M2 12a1 1 0 0 0 .58.91l8.6 3.91a2 2 0 0 0 1.65 0l8.58-3.9A1 1 0 0 0 22 12"),
    IconElement::path("M2 17a1 1 0 0 0 .58.91l8.6 3.91a2 2 0 0 0 1.65 0l8.58-3.9A1 1 0 0 0 22 17"),
]);

/// Lucide: `settings`.
pub const SETTINGS_ICON: IconDefinition = IconDefinition::new(&[
    IconElement::path(
        "M9.671 4.136a2.34 2.34 0 0 1 4.659 0 2.34 2.34 0 0 0 3.319 1.915 2.34 2.34 0 0 1 2.33 4.033 2.34 2.34 0 0 0 0 3.831 2.34 2.34 0 0 1-2.33 4.033 2.34 2.34 0 0 0-3.319 1.915 2.34 2.34 0 0 1-4.659 0 2.34 2.34 0 0 0-3.32-1.915 2.34 2.34 0 0 1-2.33-4.033 2.34 2.34 0 0 0 0-3.831A2.34 2.34 0 0 1 6.35 6.051a2.34 2.34 0 0 0 3.319-1.915",
    ),
    IconElement::circle(12.0, 12.0, 3.0),
]);

/// Lucide: `hand`.
pub const HAND_ICON: IconDefinition = IconDefinition::new(&[
    IconElement::path("M18 11V6a2 2 0 0 0-2-2a2 2 0 0 0-2 2"),
    IconElement::path("M14 10V4a2 2 0 0 0-2-2a2 2 0 0 0-2 2v2"),
    IconElement::path("M10 10.5V6a2 2 0 0 0-2-2a2 2 0 0 0-2 2v8"),
    IconElement::path(
        "M18 8a2 2 0 1 1 4 0v6a8 8 0 0 1-8 8h-2c-2.8 0-4.5-.86-5.99-2.34l-3.6-3.6a2 2 0 0 1 2.83-2.82L7 15",
    ),
]);

/// Lucide: `log-out`.
pub const LOG_OUT_ICON: IconDefinition = IconDefinition::new(&[
    IconElement::path("m16 17 5-5-5-5"),
    IconElement::path("M21 12H9"),
    IconElement::path("M9 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h4"),
]);

/// Lucide: `search`.
pub const SEARCH_ICON: IconDefinition = IconDefinition::new(&[
    IconElement::path("m21 21-4.34-4.34"),
    IconElement::circle(11.0, 11.0, 8.0),
]);

/// Lucide: `play`, filled.
pub const FILLED_PLAY_ICON: IconDefinition = IconDefinition::new(&[IconElement::filled_path(
    "M5 5a2 2 0 0 1 3.008-1.728l11.997 6.998a2 2 0 0 1 .003 3.458l-12 7A2 2 0 0 1 5 19z",
)]);

/// Lucide: `pause`, filled.
pub const FILLED_PAUSE_ICON: IconDefinition = IconDefinition::new(&[
    IconElement::filled_round_rect(14.0, 3.0, 5.0, 18.0, 1.0),
    IconElement::filled_round_rect(5.0, 3.0, 5.0, 18.0, 1.0),
]);

/// Custom split marker (filled circle).
pub const SPLIT_ICON: IconDefinition =
    IconDefinition::new(&[IconElement::filled_circle(12.0, 12.0, 7.0)]);

/// Lucide: `rotate-ccw`, with custom pause bars.
pub const UNDO_ALL_PAUSES_ICON: IconDefinition = IconDefinition::new(&[
    IconElement::path("M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8"),
    IconElement::path("M3 3v5h5"),
    IconElement::path("M10 8.5v7"),
    IconElement::path("M14 8.5v7"),
]);

/// Lucide: `square-pen`.
pub const SQUARE_PEN_ICON: IconDefinition = IconDefinition::new(&[
    IconElement::path("M12 3H5a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h14a2 2 0 0 0 2-2v-7"),
    IconElement::path(
        "M18.375 2.625a1 1 0 0 1 3 3l-9.013 9.014a2 2 0 0 1-.853.505l-2.873.84a.5.5 0 0 1-.62-.62l.84-2.873a2 2 0 0 1 .506-.852z",
    ),
]);

/// Lucide: `folder-open`.
pub const FOLDER_OPEN_ICON: IconDefinition = IconDefinition::new(&[IconElement::path(
    "m6 14 1.5-2.9A2 2 0 0 1 9.24 10H20a2 2 0 0 1 1.94 2.5l-1.54 6a2 2 0 0 1-1.95 1.5H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h3.9a2 2 0 0 1 1.69.9l.81 1.2a2 2 0 0 0 1.67.9H18a2 2 0 0 1 2 2v2",
)]);

/// Lucide: `save`.
pub const SAVE_ICON: IconDefinition = IconDefinition::new(&[
    IconElement::path(
        "M15.2 3a2 2 0 0 1 1.4.6l3.8 3.8a2 2 0 0 1 .6 1.4V19a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2z",
    ),
    IconElement::path("M17 21v-7a1 1 0 0 0-1-1H8a1 1 0 0 0-1 1v7"),
    IconElement::path("M7 3v4a1 1 0 0 0 1 1h7"),
]);
