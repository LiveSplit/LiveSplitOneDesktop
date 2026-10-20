//! Owns construction and the private widgets of the splits editor's segment table.
//! Run-editor mutations and window workflows remain with the editor/controller; this
//! module only publishes their existing actions. Callers supply UI-thread-confined
//! handles indexed by the semantic segment/group identities in the core snapshot
//! and resolved language for table headings; authored comparison names stay exact.
//! Row composition, comparison dragging and semantic selection stay here; generic
//! navigation and viewport mechanics receive cells and explicit policy inputs.
//! Appearance snapshots configure captured text/scrollbars; retained owner readers
//! serve existing live header, viewport and row paint without owning preferences.

use std::{cell::RefCell, rc::Rc};

use livesplit_core::{
    run::editor::{RowState as RunEditorRow, State as RunEditorState},
    settings::ImageCache,
};
use livesplit_gui::{
    PopupSourceId,
    skia_safe::{Color, Image as SkiaImage},
    theme::{Appearance, AppearanceHandle},
    widgets::{
        Insets, PanelStyle, PopupMenuHandle, TableViewport, TableViewportColors, TextInputHandle,
        Widget,
    },
};

use crate::{
    localization::LanguageHandle,
    windows::splits_editor_window::{
        action::SplitsEditorAction,
        segments::{
            EditorRowTarget, HoveredSegmentRowHandle, SegmentCellChrome, SegmentRowInputHandles,
            SelectedSegmentHandle,
        },
        segments_table::header::segments_table_header,
        util::decode_cached_icon,
    },
};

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

#[derive(Clone)]
struct SegmentsTableRowData {
    target: EditorRowTarget,
    is_indented: bool,
    starts_new_section: bool,
    has_explicit_icon: bool,
    icon: Option<SkiaImage>,
}

pub(super) struct SegmentsTableHandles {
    pub(super) popups: livesplit_gui::PopupCommandProducer,
    pub(super) hovered_row: HoveredSegmentRowHandle,
    pub(super) selected_segment: SelectedSegmentHandle,
    pub(super) segment_icon_menu: PopupMenuHandle,
    pub(super) segment_icon_menu_source: PopupSourceId,
    pub(super) segment_icon_menu_row: Rc<RefCell<Option<EditorRowTarget>>>,
    pub(super) comparison_header_menu: PopupMenuHandle,
    pub(super) comparison_header_menu_source: PopupSourceId,
    pub(super) comparison_header_menu_name: Rc<RefCell<Option<String>>>,
}

// Menu ownership and the semantic target travel together through row assembly.
// Shared handles remain UI-thread confined; opening publishes the target first.
#[derive(Clone)]
struct SegmentIconMenuHandles {
    popups: livesplit_gui::PopupCommandProducer,
    menu: PopupMenuHandle,
    source: PopupSourceId,
    row: Rc<RefCell<Option<EditorRowTarget>>>,
}

pub(super) fn build_segments_table(
    state: &RunEditorState,
    image_cache: &ImageCache,
    row_inputs: &[SegmentRowInputHandles],
    group_names: &[TextInputHandle<SegmentCellChrome>],
    handles: SegmentsTableHandles,
    language: LanguageHandle,
    appearance: AppearanceHandle,
) -> impl Widget<SplitsEditorAction> + use<> {
    let SegmentsTableHandles {
        popups,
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
        &popups,
    );
    let table = body::build(
        &data,
        SegmentsTableInputs {
            segments: row_inputs,
            groups: group_names,
        },
        hovered_row,
        selected_segment,
        SegmentIconMenuHandles {
            popups,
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

struct SegmentsTableInputs<'a> {
    segments: &'a [SegmentRowInputHandles],
    groups: &'a [TextInputHandle<SegmentCellChrome>],
}

enum TableRowInputs {
    Segment(SegmentRowInputHandles),
    Group(TextInputHandle<SegmentCellChrome>),
}

fn segments_table_content_width(comparison_count: usize) -> f32 {
    52.0 + 180.0 + 110.0 + 110.0 + 110.0 + 120.0 * comparison_count as f32
}

fn segments_table_scroll_style(appearance: Appearance) -> PanelStyle {
    let mut style = appearance.panel_style();
    style.viewport_padding = 0.0;
    style.content_padding = Insets::default();
    style.scrollbar_gutter = 0.0;
    style.scrollbar_margin = 6.0;
    style.shadow = Color::TRANSPARENT;
    style.border_radius = 0.0;
    style
}
