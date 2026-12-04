//! Owns fixed-header composition, comparison dragging and comparison menu cells.
//! It reports existing editor actions without mutating run data or controlling the
//! viewport. Callers supply the snapshot comparison order and UI-thread menu handles;
//! headings snapshot the supplied reader. Cell menus resolve its live language
//! when clicked so they retain their event-time snapshot.
//! Heading text captures construction-time appearance; the background retains the
//! same owner's reader for live paint without replacing comparison/drag state.

use crate::{
    localization::{Label, LanguageHandle, resolve},
    ui::{
        editor_controls::fixed_size::FixedSize,
        windows::editors::splits::{
            comparisons::{ComparisonsCommand, build_comparison_header_menu_entries},
            segments::table::{
                SEGMENT_TABLE_ICON_CELL_WIDTH, SEGMENT_TABLE_NAME_MIN_WIDTH, SegmentsTableData,
                TimeColumns, comparison_accessibility_label,
                menu_cell::{MenuCell, Popup},
                segments_table_columns_rect, segments_table_columns_width,
            },
            shell::action::{SplitsEditorAction, SplitsEditorCommand},
        },
    },
};
use livesplit_gui::{
    AccessibilityBuilder, FontContext, FrameRequest, GuiResult, PopupSourceId,
    accesskit::{ActionRequest, NodeId},
    graphics::{Canvas, Paint, Point, Rect},
    input::{CursorIcon, ElementState, MouseButton},
    theme::{Appearance, AppearanceHandle},
    widgets::{
        Align, Event, Flexible, HorizontalAlign, Insets, Measure, MenuTarget, Padding,
        PopupMenuHandle, Row, TabStart, TextBlock, TextBlockStyle, Update, VerticalAlign, Widget,
    },
};
use std::{cell::RefCell, rc::Rc};

#[cfg(test)]
mod appearance_tests;

pub struct SegmentsTableHeaderWidget {
    content: Row<SplitsEditorAction>,
    wrap_headings: bool,
    language: LanguageHandle,
    comparison_count: usize,
    comparison_width: f32,
    rect: Rect,
    cursor_position: Point,
    hovered_comparison: Option<usize>,
    pointer_down: bool,
    pressed_comparison: Option<usize>,
    drag_start_position: Option<Point>,
    drag_origin: Option<usize>,
    // Derived UI-thread paint data only; no application, native owner or callback.
    appearance: AppearanceHandle,
}

const COMPARISON_HEADER_DRAG_START_DISTANCE_SQUARED: f32 = 16.0;

impl Widget<SplitsEditorAction> for SegmentsTableHeaderWidget {
    fn handle_event(&mut self, event: Event<'_>) -> Update<SplitsEditorAction> {
        match event {
            Event::CursorMoved { position, .. } | Event::PointerPosition { position } => {
                self.cursor_position = position;
                let hovered_comparison = self.comparison_index_at_position(position);
                let mut changed = hovered_comparison != self.hovered_comparison;
                self.hovered_comparison = hovered_comparison;

                if matches!(event, Event::CursorMoved { .. })
                    && self.pointer_down
                    && self.drag_origin.is_none()
                    && let (Some(pressed_comparison), Some(start)) =
                        (self.pressed_comparison, self.drag_start_position)
                {
                    let delta_x = position.x - start.x;
                    let delta_y = position.y - start.y;

                    if delta_x * delta_x + delta_y * delta_y
                        >= COMPARISON_HEADER_DRAG_START_DISTANCE_SQUARED
                    {
                        self.drag_origin = Some(pressed_comparison);
                        changed = true;
                    }
                }

                let mut update = self.content.handle_event(event);
                update.needs_redraw |= changed;
                update
            }
            Event::CursorLeft => {
                let changed = self.hovered_comparison.take().is_some();
                let mut update = self.content.handle_event(event);
                update.needs_redraw |= changed;
                update
            }

            Event::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => {
                self.pointer_down = self.hovered_comparison.is_some();
                self.pressed_comparison = self.hovered_comparison;
                self.drag_start_position = self.hovered_comparison.map(|_| self.cursor_position);
                self.drag_origin = None;
                self.content.handle_event(event)
            }

            Event::MouseInput {
                state: ElementState::Released,
                button: MouseButton::Left,
                ..
            } => {
                let mut update = self.content.handle_event(event);
                let pointer_down = self.pointer_down;
                let drag_origin = self.drag_origin;
                let target_index = self.hovered_comparison;
                self.pointer_down = false;
                self.pressed_comparison = None;
                self.drag_start_position = None;
                self.drag_origin = None;

                if let (Some(source_index), Some(target_index)) = (drag_origin, target_index)
                    && source_index != target_index
                {
                    update.needs_redraw = true;

                    update.message = Some(
                        SplitsEditorCommand::Comparisons(ComparisonsCommand::MoveComparison(
                            source_index,
                            target_index,
                        ))
                        .with_language(&self.language),
                    );
                } else {
                    update.needs_redraw |= pointer_down || drag_origin.is_some();
                }

                update
            }

            Event::MouseInput {
                state: ElementState::Released,
                ..
            } => {
                let changed = self.pointer_down || self.drag_origin.is_some();
                self.pointer_down = false;
                self.pressed_comparison = None;
                self.drag_start_position = None;
                self.drag_origin = None;
                let mut update = self.content.handle_event(event);
                update.needs_redraw |= changed;
                update
            }
            _ => self.content.handle_event(event),
        }
    }

    fn append_accessibility(
        &self,
        builder: &mut AccessibilityBuilder,
        path: &mut Vec<usize>,
        nodes: &mut Vec<NodeId>,
    ) {
        self.content.append_accessibility(builder, path, nodes);
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> Update<SplitsEditorAction> {
        self.content.handle_accessibility_action(path, request)
    }

    fn frame_request(&self) -> FrameRequest {
        self.content.frame_request()
    }

    fn tab_start(&self) -> Option<TabStart> {
        self.content.tab_start()
    }

    fn has_focus(&self) -> bool {
        self.content.has_focus()
    }

    fn clear_focus(&mut self) -> bool {
        self.content.clear_focus()
    }

    fn focus_first(&mut self) -> bool {
        self.content.focus_first()
    }

    fn focus_last(&mut self) -> bool {
        self.content.focus_last()
    }

    fn advance_focus_within(&mut self, backwards: bool) -> bool {
        self.content.advance_focus_within(backwards)
    }

    fn measure(&mut self, fonts: &FontContext, available_width: f32) -> GuiResult<Measure> {
        // The default single-line header has a fixed height. Once labels
        // wrap, measure the same columns that layout uses beside the scrollbar.
        let height = if self.wrap_headings {
            self.content
                .measure(fonts, segments_table_columns_width(available_width))?
                .height
        } else {
            MIN_HEADER_HEIGHT
        };
        Ok(Measure {
            width: available_width.max(0.0),
            height,
        })
    }

    fn layout(&mut self, fonts: &FontContext, rect: Rect) -> GuiResult<()> {
        // The background spans `rect`; the cells end before the scrollbar.
        self.rect = rect;
        self.content
            .layout(fonts, segments_table_columns_rect(rect))
    }

    fn draw(&mut self, canvas: &Canvas, fonts: &FontContext, caret_visible: bool) -> GuiResult<()> {
        let mut background = Paint::default();
        background.set_anti_alias(true);
        background.set_color(self.appearance.get().dark_row_color());
        canvas.draw_rect(self.rect, &background);

        self.content.draw(canvas, fonts, caret_visible)
    }

    fn cursor_icon(&self) -> CursorIcon {
        if self.drag_origin.is_some() {
            CursorIcon::Grabbing
        } else if self.hovered_comparison.is_some() {
            CursorIcon::Pointer
        } else {
            CursorIcon::Default
        }
    }

    fn focused_rect(&self) -> Option<Rect> {
        self.content.focused_rect()
    }
}

impl SegmentsTableHeaderWidget {
    fn comparison_index_at_position(&self, position: Point) -> Option<usize> {
        // The comparisons are the trailing columns. Counting them back from
        // the columns' end stays right when the name column grows to fill a
        // table wider than its columns need.
        let columns = segments_table_columns_rect(self.rect);

        if position.x < columns.left
            || position.x >= columns.right
            || position.y < columns.top
            || position.y >= columns.bottom
        {
            return None;
        }

        let comparisons_left = columns.right - self.comparison_width * self.comparison_count as f32;
        let comparison_x = position.x - comparisons_left;

        if comparison_x < 0.0 {
            return None;
        }

        let comparison_index = (comparison_x / self.comparison_width).floor() as usize;
        (comparison_index < self.comparison_count).then_some(comparison_index)
    }
}

pub fn segments_table_header(
    data: &SegmentsTableData,
    comparison_header_menu: PopupMenuHandle,
    comparison_header_menu_source: PopupSourceId,
    comparison_header_menu_name: Rc<RefCell<Option<String>>>,
    language: LanguageHandle,
    appearance: AppearanceHandle,
    popups: &livesplit_gui::PopupCommandProducer,
) -> SegmentsTableHeaderWidget {
    let lang = language.get();
    let captured = appearance.get();
    let widths = TimeColumns::new(captured);
    let mut content = Row::new()
        .spacing(0.0)
        .vertical_align(VerticalAlign::Center)
        .push(segments_table_header_cell(
            resolve(Label::Icon, lang),
            SEGMENT_TABLE_ICON_CELL_WIDTH,
            HorizontalAlign::Center,
            captured,
        ))
        .push(
            Flexible::new(segments_table_header_text(
                resolve(Label::SegmentName, lang),
                HorizontalAlign::Start,
                captured,
            ))
            .grow(1.0)
            .min_width(SEGMENT_TABLE_NAME_MIN_WIDTH),
        )
        .push(segments_table_header_cell(
            resolve(Label::SplitTime, lang),
            widths.time,
            HorizontalAlign::End,
            captured,
        ))
        .push(segments_table_header_cell(
            resolve(Label::SegmentTime, lang),
            widths.time,
            HorizontalAlign::End,
            captured,
        ))
        .push(segments_table_header_cell(
            resolve(Label::BestSegment, lang),
            widths.time,
            HorizontalAlign::End,
            captured,
        ));

    for comparison in &data.comparison_names {
        content = content.push(segments_table_custom_comparison_header_cell(
            comparison.clone(),
            comparison_header_menu.clone(),
            comparison_header_menu_source.clone(),
            comparison_header_menu_name.clone(),
            language.clone(),
            captured,
            popups,
        ));
    }

    SegmentsTableHeaderWidget {
        content,
        wrap_headings: captured.text_scale().is_enlarged(),
        language,
        comparison_count: data.comparison_names.len(),
        comparison_width: widths.comparison,
        rect: Rect::new_empty(),
        cursor_position: Point::new(0.0, 0.0),
        hovered_comparison: None,
        pointer_down: false,
        pressed_comparison: None,
        drag_start_position: None,
        drag_origin: None,
        appearance,
    }
}

fn segments_table_header_text(
    text: impl Into<String>,
    horizontal_align: HorizontalAlign,
    appearance: Appearance,
) -> Padding<SplitsEditorAction> {
    let block = TextBlock::new(
        text,
        TextBlockStyle {
            wrap: appearance.text_scale().is_enlarged(),
            ..appearance.body_text_style()
        },
    );
    padded_heading(block, horizontal_align)
}

fn padded_heading(block: TextBlock, align: HorizontalAlign) -> Padding<SplitsEditorAction> {
    Padding::new(
        Insets::symmetric(8.0, 6.0),
        Align::new(block)
            .horizontal(align)
            .vertical(VerticalAlign::Center),
    )
}

/// Original single-line header height, in logical pixels.
const MIN_HEADER_HEIGHT: f32 = 32.0;

fn segments_table_header_cell(
    text: impl Into<String>,
    width: f32,
    horizontal_align: HorizontalAlign,
    appearance: Appearance,
) -> FixedSize<SplitsEditorAction> {
    FixedSize::new(
        segments_table_header_text(text, horizontal_align, appearance),
        width,
        MIN_HEADER_HEIGHT,
    )
    .fit_content_height(appearance.text_scale().is_enlarged())
}

fn segments_table_custom_comparison_header_cell(
    comparison: String,
    popup_menu: PopupMenuHandle,
    popup_source_id: PopupSourceId,
    popup_name: Rc<RefCell<Option<String>>>,
    language: LanguageHandle,
    appearance: Appearance,
    popups: &livesplit_gui::PopupCommandProducer,
) -> FixedSize<SplitsEditorAction> {
    let target = MenuTarget::new(
        comparison_accessibility_label(&comparison, language.get()),
        appearance.button_style(),
        popup_source_id,
        popups,
    );
    // Comparisons are authored strings of unbounded length. A single
    // comparison must never grow the fixed header until it hides every split.
    // The menu target exposes its complete name even when the line is elided.
    let content = if !appearance.text_scale().is_enlarged() {
        segments_table_header_text(comparison.clone(), HorizontalAlign::End, appearance)
    } else {
        padded_heading(
            TextBlock::new(comparison.clone(), appearance.body_text_style()).ellipsize(),
            HorizontalAlign::End,
        )
    };
    let popup = Popup {
        handle: popup_menu,
        width: 220.0,
    };
    let cell = MenuCell::new(target, Box::new(content), popup, move |menu| {
        menu.set_entries(build_comparison_header_menu_entries(language.get()));
        *popup_name.borrow_mut() = Some(comparison.clone());
    });
    FixedSize::new(
        cell,
        TimeColumns::new(appearance).comparison,
        MIN_HEADER_HEIGHT,
    )
    .fit_content_height(appearance.text_scale().is_enlarged())
}

#[cfg(test)]
mod tests {
    //! CPU heading order/text contract without popup or drag events.
    //! Caller-authored comparison names and shared popup targets remain intact;
    //! native positioning, focus and menu creation are outside this fixture.

    use crate::{
        localization::{Label, LiveLanguage, SUPPORTED_LANGUAGES, resolve},
        ui::windows::editors::splits::segments::table::{
            SegmentsTableData, header::segments_table_header,
        },
    };

    use livesplit_gui::{
        AccessibilityBuilder, FontContext, PopupCommandQueue, PopupSourceId,
        accesskit::Role,
        graphics::{Rect, text::FontMgr},
        theme::{Appearance, LiveAppearance},
        widgets::{PopupMenuHandle, Widget},
    };

    use std::{cell::RefCell, rc::Rc};

    #[test]
    fn headings_use_supplied_language_and_preserve_authored_comparison_order() {
        let fonts = FontContext::new(FontMgr::new());
        let comparisons = ["  authored.æ¯”è¼ƒ <tag>  ", "second.comparison"];

        let data = SegmentsTableData {
            comparison_names: comparisons.map(str::to_owned).to_vec(),
            rows: Vec::new(),
        };

        let menu = PopupMenuHandle::new(Vec::new());
        let source = PopupSourceId::new();
        let target = Rc::new(RefCell::new(Some("unchanged.target".to_owned())));

        for &lang in SUPPORTED_LANGUAGES {
            let mut header = segments_table_header(
                &data,
                menu.clone(),
                source.clone(),
                target.clone(),
                LiveLanguage::new(lang).reader(),
                LiveAppearance::new(Appearance::Dark).reader(),
                &PopupCommandQueue::new().producer(),
            );

            // The width includes every fixed heading and both comparison cells;
            // layout is logical and uses CPU fonts, without a native viewport.
            let bounds = Rect::from_xywh(0.0, 0.0, 1200.0, 32.0);
            header
                .layout(&fonts, bounds)
                .expect("the header lays out with CPU fonts");
            let mut builder = AccessibilityBuilder::new("fixture", bounds);
            let mut nodes = Vec::new();
            header.append_accessibility(&mut builder, &mut Vec::new(), &mut nodes);
            let tree = builder.finish(nodes).into_parts().0;
            let actual: Vec<_> = tree
                .nodes
                .iter()
                .filter(|(_, node)| node.role() != Role::Window)
                .filter_map(|(_, node)| {
                    if node.role() == Role::Label {
                        node.value()
                    } else {
                        node.label()
                    }
                })
                .collect();
            let expected = [
                Label::Icon,
                Label::SegmentName,
                Label::SplitTime,
                Label::SegmentTime,
                Label::BestSegment,
            ]
            .map(|label| resolve(label, lang));

            assert_eq!(
                actual,
                expected.into_iter().chain(comparisons).collect::<Vec<_>>()
            );

            assert_eq!(header.comparison_count, comparisons.len());
            assert_eq!(target.borrow().as_deref(), Some("unchanged.target"));
            assert!(header.focus_first());
            let first = header.focused_rect().unwrap();
            assert!(header.advance_focus_within(false));
            assert!(header.focused_rect().unwrap().left > first.left);
            assert!(header.clear_focus());
        }
    }
}
