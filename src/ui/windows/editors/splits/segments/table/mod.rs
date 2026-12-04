//! Owns construction and the private widgets of the splits editor's segment table.
//! Run-editor mutations and window workflows remain with the editor/controller; this
//! module only publishes their existing actions. Callers supply UI-thread-confined
//! handles indexed by the semantic segment/group identities in the core snapshot
//! and resolved language for table headings; authored comparison names stay exact.
//! Row composition, comparison dragging and semantic selection stay here; generic
//! navigation and viewport mechanics receive cells and explicit policy inputs.
//! Appearance snapshots configure captured text/scrollbars; retained owner readers
//! serve existing live header, viewport and row paint without owning preferences.

use crate::{
    localization::{Label, LanguageHandle, resolve},
    ui::{
        editor_controls::{EditorControls, images::decode_cached_icon},
        windows::editors::splits::{
            segments::{
                EditorRowTarget, SegmentCellChrome, SegmentIconMenu, SegmentRowInputHandles,
                SelectedSegmentHandle, table::header::segments_table_header,
            },
            shell::{
                action::SplitsEditorAction,
                style::{PANEL_SCROLLBAR_LANE_WIDTH, editor_panel_scroll_style},
            },
        },
    },
};
use livesplit_core::{
    Lang,
    run::editor::{RowState as RunEditorRow, State as RunEditorState},
    settings::ImageCache,
};
use livesplit_gui::{
    PopupSourceId,
    graphics::{Image as RasterImage, Rect},
    theme::{Appearance, AppearanceHandle},
    widgets::{
        Insets, PanelStyle, PopupMenuHandle, TableViewport, TableViewportColors, TextInputHandle,
        Widget,
    },
};
use std::{cell::RefCell, rc::Rc};

mod body;
mod header;
mod icon;
mod menu_cell;
mod row;

#[cfg(test)]
mod appearance_tests;

// Keep semantic row identities and comparison-cell construction together: the
// window shell chooses the active tab, while this assembly translates domain
// handles into generic navigation/scrolling inputs. The generic widgets never
// need to know whether a position represents a segment or a group heading.

#[derive(Clone)]
struct SegmentsTableData {
    comparison_names: Vec<String>,
    rows: Vec<SegmentsTableRowData>,
}

// Imported comparisons can have an empty or whitespace-only name. Keep its
// exact identity for editing, but give the column an audible name in the tree.
fn comparison_accessibility_label(name: &str, lang: Lang) -> &str {
    if name.trim().is_empty() {
        resolve(Label::ComparisonTime, lang)
    } else {
        name
    }
}

#[derive(Clone)]
struct SegmentsTableRowData {
    target: EditorRowTarget,
    is_indented: bool,
    starts_new_section: bool,
    has_explicit_icon: bool,
    icon: Option<RasterImage>,
}

pub struct SegmentsTableHandles {
    pub controls: EditorControls,
    pub selected_segment: SelectedSegmentHandle,
    pub segment_icon_menu: SegmentIconMenu,
    pub comparison_header_menu: PopupMenuHandle,
    pub comparison_header_menu_source: PopupSourceId,
    pub comparison_header_menu_name: Rc<RefCell<Option<String>>>,
}

// Every cell shares the editor session. Icon cells also need the menu and
// semantic target so a selection can be routed back to the right row.
// Shared handles remain UI-thread confined; opening publishes the target first.
#[derive(Clone)]
struct SegmentRowControls {
    controls: EditorControls,
    menu: SegmentIconMenu,
}

pub fn build_segments_table(
    state: &RunEditorState,
    image_cache: &ImageCache,
    row_inputs: &[SegmentRowInputHandles],
    group_names: &[TextInputHandle<SegmentCellChrome>],
    handles: SegmentsTableHandles,
    language: LanguageHandle,
    appearance: AppearanceHandle,
) -> impl Widget<SplitsEditorAction> + use<> {
    let SegmentsTableHandles {
        controls,
        selected_segment,
        segment_icon_menu,
        comparison_header_menu,
        comparison_header_menu_source,
        comparison_header_menu_name,
    } = handles;

    let data = SegmentsTableData {
        comparison_names: state.comparison_names.clone(),
        // Presentation order comes from core; identities come from each row.
        // A group header is not a segment and has no time cells.
        rows: state
            .rows
            .iter()
            .map(|row| match row {
                RunEditorRow::Segment(segment) => SegmentsTableRowData {
                    target: EditorRowTarget::Segment(segment.segment_index),
                    icon: decode_cached_icon(image_cache, &segment.icon),
                    is_indented: segment.is_indented,
                    starts_new_section: segment.starts_new_section,
                    has_explicit_icon: true,
                },
                RunEditorRow::SegmentGroup(group) => SegmentsTableRowData {
                    target: EditorRowTarget::Group(group.group_index),
                    icon: decode_cached_icon(image_cache, &group.icon),
                    is_indented: false,
                    starts_new_section: true,
                    has_explicit_icon: group.has_explicit_icon,
                },
            })
            .collect(),
    };

    let header = segments_table_header(
        &data,
        comparison_header_menu,
        comparison_header_menu_source,
        comparison_header_menu_name,
        language.clone(),
        appearance.clone(),
        &controls.popups,
    );

    let table = body::build(
        &data,
        SegmentsTableInputs {
            segments: row_inputs,
            groups: group_names,
        },
        selected_segment,
        SegmentRowControls {
            controls,
            menu: segment_icon_menu,
        },
        language,
        appearance.clone(),
    );

    TableViewport::new(
        segments_table_scroll_style(appearance.get()),
        TimeColumns::new(appearance.get()).table_width(state.comparison_names.len()),
        header,
        table,
        move || {
            let appearance = appearance.get();
            TableViewportColors {
                fill: appearance.dark_row_color(),
                border: appearance.border_color(),
            }
        },
    )
}

/// Keep the virtualized body, editable cells and their hit targets on the
/// same uniform stride. Retain the pointer target when smaller text is used.
fn row_height(appearance: Appearance) -> f32 {
    const DEFAULT: f32 = 30.0;
    appearance.text_scale().control_extent(DEFAULT)
}

const SEGMENT_TABLE_ICON_CELL_WIDTH: f32 = 52.0;
/// The name gets any spare width, but in a narrow editor it gives way to the
/// timing columns down to this many logical pixels before the table scrolls.
const SEGMENT_TABLE_NAME_MIN_WIDTH: f32 = 140.0;
/// Numeric fields are single-line, so their columns expand with the digits.
/// The viewport scrolls horizontally when the resulting table is wider than
/// the editor. Header hit testing and the virtualized cells use these same widths.
#[derive(Clone, Copy)]
struct TimeColumns {
    time: f32,
    comparison: f32,
}

impl TimeColumns {
    fn new(appearance: Appearance) -> Self {
        let scale = appearance.text_scale();
        Self {
            time: scale.control_extent(110.0),
            comparison: scale.control_extent(120.0),
        }
    }

    fn table_width(self, comparison_count: usize) -> f32 {
        SEGMENT_TABLE_ICON_CELL_WIDTH
            + SEGMENT_TABLE_NAME_MIN_WIDTH
            + 3.0 * self.time
            + self.comparison * comparison_count as f32
            + PANEL_SCROLLBAR_LANE_WIDTH
    }
}

struct SegmentsTableInputs<'a> {
    segments: &'a [SegmentRowInputHandles],
    groups: &'a [TextInputHandle<SegmentCellChrome>],
}

enum TableRowInputs {
    Segment(SegmentRowInputHandles),
    Group(TextInputHandle<SegmentCellChrome>),
}

/// The part of a header or row at `rect` that holds its columns, leaving the
/// trailing inset under the vertical scrollbar to the row's background.
fn segments_table_columns_rect(rect: Rect) -> Rect {
    Rect::new(
        rect.left,
        rect.top,
        rect.left + segments_table_columns_width(rect.width()),
        rect.bottom,
    )
}

/// Available column width during both measurement and final placement.
fn segments_table_columns_width(width: f32) -> f32 {
    (width - PANEL_SCROLLBAR_LANE_WIDTH).max(0.0)
}

fn segments_table_scroll_style(appearance: Appearance) -> PanelStyle {
    PanelStyle {
        content_padding: Insets::default(),
        ..editor_panel_scroll_style(appearance)
    }
}
