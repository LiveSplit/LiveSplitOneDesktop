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
    windows::{
        EditorControls,
        splits_editor_window::{
            action::SplitsEditorAction,
            segments::{
                EditorRowTarget, HoveredSegmentRowHandle, SegmentCellChrome,
                SegmentRowInputHandles, SelectedSegmentHandle,
            },
            segments_table::header::segments_table_header,
            util::decode_cached_icon,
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
    graphics::{Color, Image as RasterImage, Rect},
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
    pub hovered_row: HoveredSegmentRowHandle,
    pub selected_segment: SelectedSegmentHandle,
    pub segment_icon_menu: PopupMenuHandle,
    pub segment_icon_menu_source: PopupSourceId,
    pub segment_icon_menu_row: Rc<RefCell<Option<EditorRowTarget>>>,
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
    menu: PopupMenuHandle,
    source: PopupSourceId,
    row: Rc<RefCell<Option<EditorRowTarget>>>,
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
        hovered_row,
        selected_segment,
        segment_icon_menu,
        segment_icon_menu_source,
        segment_icon_menu_row,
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
        hovered_row,
        selected_segment,
        SegmentRowControls {
            controls,
            menu: segment_icon_menu,
            source: segment_icon_menu_source,
            row: segment_icon_menu_row,
        },
        language,
        appearance.clone(),
    );

    TableViewport::new(
        segments_table_scroll_style(appearance.get()),
        segments_table_content_width(state.comparison_names.len()),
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

const SEGMENT_TABLE_ROW_HEIGHT: f32 = 30.0;
const SEGMENT_TABLE_ICON_CELL_WIDTH: f32 = 52.0;
/// Logical width of the table's vertical scrollbar.
const SEGMENT_TABLE_SCROLLBAR_WIDTH: f32 = 10.0;
/// Logical gap between the scrollbar and the table's trailing border.
const SEGMENT_TABLE_SCROLLBAR_MARGIN: f32 = 6.0;
/// Logical width the header and rows keep free of columns at their trailing
/// edge: the vertical scrollbar's lane. The viewport's scrollbar floats over
/// the rows, whose backgrounds run to the border, so the columns end where
/// the scrollbar begins and the trailing cells' own text padding keeps their
/// text clear of it.
const SEGMENT_TABLE_TRAILING_INSET: f32 =
    SEGMENT_TABLE_SCROLLBAR_MARGIN + SEGMENT_TABLE_SCROLLBAR_WIDTH;
/// Logical width of each comparison's column, the trailing columns.
const SEGMENT_TABLE_COMPARISON_CELL_WIDTH: f32 = 120.0;

struct SegmentsTableInputs<'a> {
    segments: &'a [SegmentRowInputHandles],
    groups: &'a [TextInputHandle<SegmentCellChrome>],
}

enum TableRowInputs {
    Segment(SegmentRowInputHandles),
    Group(TextInputHandle<SegmentCellChrome>),
}

fn segments_table_content_width(comparison_count: usize) -> f32 {
    52.0 + 180.0
        + 110.0
        + 110.0
        + 110.0
        + SEGMENT_TABLE_COMPARISON_CELL_WIDTH * comparison_count as f32
        + SEGMENT_TABLE_TRAILING_INSET
}

/// The part of a header or row at `rect` that holds its columns, leaving the
/// trailing inset under the vertical scrollbar to the row's background.
fn segments_table_columns_rect(rect: Rect) -> Rect {
    Rect::new(
        rect.left,
        rect.top,
        (rect.right - SEGMENT_TABLE_TRAILING_INSET).max(rect.left),
        rect.bottom,
    )
}

fn segments_table_scroll_style(appearance: Appearance) -> PanelStyle {
    let mut style = appearance.panel_style();
    style.viewport_padding = 0.0;
    style.content_padding = Insets::default();
    style.scrollbar_gutter = 0.0;
    style.scrollbar_width = SEGMENT_TABLE_SCROLLBAR_WIDTH;
    style.scrollbar_margin = SEGMENT_TABLE_SCROLLBAR_MARGIN;
    style.shadow = Color::TRANSPARENT;
    style.border_radius = 0.0;
    style
}
