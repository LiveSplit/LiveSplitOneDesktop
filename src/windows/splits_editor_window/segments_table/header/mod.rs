//! Owns fixed-header composition, comparison dragging and comparison menu cells.
//! It reports existing editor actions without mutating run data or controlling the
//! viewport. Callers supply the snapshot comparison order and UI-thread menu handles;
//! headings snapshot the supplied reader. Cell menus resolve its live language
//! when clicked so they retain their event-time snapshot.
//! Heading text captures construction-time appearance; the background retains the
//! same owner's reader for live paint without replacing comparison/drag state.

use crate::{
    localization::{Label, LanguageHandle, resolve},
    windows::splits_editor_window::{
        action::{SplitsEditorAction, SplitsEditorCommand},
        comparisons::{ComparisonsCommand, build_comparison_header_menu_entries},
        layout::FixedSize,
        segments_table::{
            SEGMENT_TABLE_COMPARISON_CELL_WIDTH, SEGMENT_TABLE_ICON_CELL_WIDTH,
            SEGMENT_TABLE_NAME_MIN_WIDTH, SEGMENT_TABLE_TIME_CELL_WIDTH, SegmentsTableData,
            comparison_accessibility_label, segments_table_columns_rect,
        },
    },
};
use livesplit_gui::{
    AccessibilityBuilder, EditingContext, FontContext, FrameRequest, GuiResult, PopupSourceId,
    accesskit::{ActionRequest, NodeId},
    graphics::{Canvas, Paint, Point, Rect},
    input::{CursorIcon, ElementState, MouseButton},
    theme::{Appearance, AppearanceHandle, FONT_SIZE_BODY},
    widgets::{
        Align, Event, Flexible, HorizontalAlign, Insets, Measure, MenuTarget, Padding,
        PopupMenuHandle, Row, TextBlock, TextBlockStyle, Update, VerticalAlign, Widget,
    },
};
use std::{cell::RefCell, rc::Rc};

#[cfg(test)]
mod appearance_tests;

pub struct SegmentsTableHeaderWidget {
    content: Row<SplitsEditorAction>,
    language: LanguageHandle,
    comparison_count: usize,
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
        // Propagate measurement failure; the wrapper determines its own reserved size.
        let _ = self.content.measure(fonts, available_width)?;
        Ok(Measure {
            width: available_width.max(0.0),
            height: 32.0,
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

        let comparisons_left =
            columns.right - SEGMENT_TABLE_COMPARISON_CELL_WIDTH * self.comparison_count as f32;
        let comparison_x = position.x - comparisons_left;

        if comparison_x < 0.0 {
            return None;
        }

        let comparison_index =
            (comparison_x / SEGMENT_TABLE_COMPARISON_CELL_WIDTH).floor() as usize;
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
            SEGMENT_TABLE_TIME_CELL_WIDTH,
            HorizontalAlign::End,
            captured,
        ))
        .push(segments_table_header_cell(
            resolve(Label::SegmentTime, lang),
            SEGMENT_TABLE_TIME_CELL_WIDTH,
            HorizontalAlign::End,
            captured,
        ))
        .push(segments_table_header_cell(
            resolve(Label::BestSegment, lang),
            SEGMENT_TABLE_TIME_CELL_WIDTH,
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
        language,
        comparison_count: data.comparison_names.len(),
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
    Padding::new(
        Insets::symmetric(8.0, 6.0),
        Align::new(TextBlock::new(
            text.into(),
            TextBlockStyle {
                font_size: FONT_SIZE_BODY,
                wrap: false,
                ..appearance.body_text_style()
            },
        ))
        .horizontal(horizontal_align)
        .vertical(VerticalAlign::Center),
    )
}

fn segments_table_header_cell(
    text: impl Into<String>,
    width: f32,
    horizontal_align: HorizontalAlign,
    appearance: Appearance,
) -> FixedSize<SplitsEditorAction> {
    FixedSize::new(
        segments_table_header_text(text, horizontal_align, appearance),
        width,
        32.0,
    )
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
    FixedSize::new(
        ComparisonHeaderCellWidget::new(
            comparison,
            popup_menu,
            popup_source_id,
            popup_name,
            language,
            appearance,
            popups,
        ),
        SEGMENT_TABLE_COMPARISON_CELL_WIDTH,
        32.0,
    )
}

struct ComparisonHeaderCellWidget {
    target: MenuTarget,
    popups: livesplit_gui::PopupCommandProducer,
    comparison: String,
    content: Box<dyn Widget<SplitsEditorAction>>,
    popup_menu: PopupMenuHandle,
    popup_source_id: PopupSourceId,
    popup_name: Rc<RefCell<Option<String>>>,
    language: LanguageHandle,
    rect: Rect,
    hovered: bool,
}

impl ComparisonHeaderCellWidget {
    fn new(
        comparison: String,
        popup_menu: PopupMenuHandle,
        popup_source_id: PopupSourceId,
        popup_name: Rc<RefCell<Option<String>>>,
        language: LanguageHandle,
        appearance: Appearance,
        popups: &livesplit_gui::PopupCommandProducer,
    ) -> Self {
        Self {
            target: MenuTarget::new(
                comparison_accessibility_label(&comparison, language.get()),
                appearance.button_style(),
            ),
            popups: popups.clone(),
            comparison: comparison.clone(),
            content: Box::new(segments_table_header_text(
                comparison,
                HorizontalAlign::End,
                appearance,
            )),
            popup_menu,
            popup_source_id,
            popup_name,
            language,
            rect: Rect::from_xywh(0.0, 0.0, 0.0, 0.0),
            hovered: false,
        }
    }

    fn hit_test(&self, point: Point) -> bool {
        point.x >= self.rect.left
            && point.x <= self.rect.right
            && point.y >= self.rect.top
            && point.y <= self.rect.bottom
    }
}

impl Widget<SplitsEditorAction> for ComparisonHeaderCellWidget {
    fn handle_event(&mut self, event: Event<'_>) -> Update<SplitsEditorAction> {
        let mut update = self.content.handle_event(event.clone());
        let (changed, invocation) = self.target.handle_event(&event);
        update.needs_redraw |= changed;

        if let Some(invocation) = invocation {
            self.popup_menu
                .set_entries(build_comparison_header_menu_entries(self.language.get()));
            *self.popup_name.borrow_mut() = Some(self.comparison.clone());

            update.needs_redraw |= invocation.open(
                &self.popup_menu,
                self.popup_source_id.clone(),
                220.0,
                &self.popups,
            );
        }

        match event {
            Event::CursorMoved { position, .. } | Event::PointerPosition { position } => {
                let hovered = self.hit_test(position);

                if hovered != self.hovered {
                    self.hovered = hovered;
                    update.needs_redraw = true;
                }
            }
            Event::CursorLeft if self.hovered => {
                self.hovered = false;
                update.needs_redraw = true;
            }
            Event::CursorLeft => {}
            _ => {}
        }

        update
    }

    fn append_accessibility(
        &self,
        builder: &mut AccessibilityBuilder,
        path: &mut Vec<usize>,
        nodes: &mut Vec<NodeId>,
    ) {
        self.target.append_accessibility(builder, path, nodes);
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> Update<SplitsEditorAction> {
        Update::redraw_if(self.target.handle_accessibility_action(path, request))
    }

    fn has_focus(&self) -> bool {
        self.target.has_focus()
    }

    fn clear_focus(&mut self) -> bool {
        self.target.clear_focus()
    }

    fn focus_first(&mut self) -> bool {
        self.target.focus()
    }

    fn focus_last(&mut self) -> bool {
        self.target.focus()
    }

    fn advance_focus_within(&mut self, _backwards: bool) -> bool {
        self.target.clear_focus();
        false
    }

    fn frame_request(&self) -> FrameRequest {
        self.content
            .frame_request()
            .merge(self.target.frame_request())
    }

    fn measure(&mut self, fonts: &FontContext, available_width: f32) -> GuiResult<Measure> {
        self.content.measure(fonts, available_width)
    }

    fn layout(&mut self, fonts: &FontContext, rect: Rect) -> GuiResult<()> {
        self.rect = rect;
        self.target.set_bounds(rect);
        self.content.layout(fonts, rect)
    }

    fn draw(&mut self, canvas: &Canvas, fonts: &FontContext, caret_visible: bool) -> GuiResult<()> {
        self.content.draw(canvas, fonts, caret_visible)?;
        self.target.draw_focus(canvas);
        Ok(())
    }

    fn ime_allowed(&self) -> bool {
        self.content.ime_allowed()
    }

    fn ime_cursor_area(&self) -> Option<livesplit_gui::ImeCursorArea> {
        self.content.ime_cursor_area()
    }

    fn contains_focused_text(&self, position: Point) -> bool {
        self.content.contains_focused_text(position)
    }

    fn editing(&self) -> Option<EditingContext> {
        self.content.editing()
    }

    fn focused_rect(&self) -> Option<Rect> {
        self.target.focused_rect()
    }

    fn cursor_icon(&self) -> CursorIcon {
        if self.hovered {
            CursorIcon::Pointer
        } else {
            self.content.cursor_icon()
        }
    }
}

#[cfg(test)]
mod tests {
    //! CPU heading order/text contract without popup or drag events.
    //! Caller-authored comparison names and shared popup targets remain intact;
    //! native positioning, focus and menu creation are outside this fixture.

    use crate::{
        localization::{Label, LiveLanguage, SUPPORTED_LANGUAGES, resolve},
        windows::splits_editor_window::segments_table::{
            SegmentsTableData, header::segments_table_header,
        },
    };

    use livesplit_gui::{
        AccessibilityBuilder, FontContext, PopupCommandQueue, PopupSourceId,
        graphics::{Rect, text::FontMgr},
        theme::{Appearance, LiveAppearance},
        widgets::{PopupMenuHandle, Widget},
    };

    use std::{cell::RefCell, rc::Rc};

    #[test]
    fn headings_use_supplied_language_and_preserve_authored_comparison_order() {
        let fonts = FontContext::new(FontMgr::new());
        let comparisons = ["  authored.比較 <tag>  ", "second.comparison"];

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
                .filter_map(|(_, node)| node.label())
                .filter(|label| *label != "fixture")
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
