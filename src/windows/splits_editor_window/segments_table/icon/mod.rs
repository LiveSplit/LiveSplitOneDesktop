//! Owns the segment/group icon cell and its existing menu publication behavior.
//! Icon decoding and run mutations stay outside this widget. Callers provide the
//! semantic row identity and UI-thread menu handles; an inherited icon retains its
//! existing rendering and menu distinction from an explicitly assigned icon.
//! Menu text reads the supplied language reader at the click boundary; painting
//! does not observe preferences or construct localized actions. Empty-cell text
//! captures the supplied appearance; image geometry and inherited alpha stay fixed.

use crate::{
    localization::{Label, LanguageHandle, resolve},
    windows::splits_editor_window::{
        action::{SplitsEditorAction, SplitsEditorCommand},
        layout::FixedSize,
        segments::{EditorRowTarget, SegmentCommand, build_segment_icon_menu_entries},
        segments_table::{
            SEGMENT_TABLE_ICON_CELL_WIDTH, SEGMENT_TABLE_ROW_HEIGHT, SegmentRowControls,
        },
    },
};
use livesplit_gui::{
    AccessibilityBuilder, EditingContext, FontContext, FrameRequest, GuiResult, PopupSourceId,
    accesskit::{ActionRequest, NodeId},
    graphics::{Canvas, Image as RasterImage, Point, Rect},
    input::{CursorIcon, ElementState, MouseButton},
    theme::{Appearance, FONT_SIZE_CONTROL},
    widgets::{
        Align, Event, HorizontalAlign, Image, ImageStyle, Measure, MenuTarget, PopupMenuHandle,
        TextBlock, TextBlockStyle, Update, VerticalAlign, Widget,
    },
};
use std::{cell::RefCell, rc::Rc};

#[cfg(test)]
mod appearance_tests;

pub fn segments_table_icon_cell(
    index: EditorRowTarget,
    icon: Option<RasterImage>,
    has_explicit_icon: bool,
    menu: SegmentRowControls,
    language: LanguageHandle,
    appearance: Appearance,
) -> FixedSize<SplitsEditorAction> {
    FixedSize::new(
        SegmentIconCellWidget::new(index, icon, has_explicit_icon, menu, language, appearance),
        SEGMENT_TABLE_ICON_CELL_WIDTH,
        SEGMENT_TABLE_ROW_HEIGHT,
    )
}

struct SegmentIconCellWidget {
    target: MenuTarget,
    popups: livesplit_gui::PopupCommandProducer,
    index: EditorRowTarget,
    language: LanguageHandle,
    has_explicit_icon: bool,
    has_icon: bool,
    content: Box<dyn Widget<SplitsEditorAction>>,
    popup_menu: PopupMenuHandle,
    popup_source_id: PopupSourceId,
    popup_row: Rc<RefCell<Option<EditorRowTarget>>>,
    rect: Rect,
    hovered: bool,
}

impl SegmentIconCellWidget {
    fn new(
        index: EditorRowTarget,
        icon: Option<RasterImage>,
        has_explicit_icon: bool,
        menu: SegmentRowControls,
        language: LanguageHandle,
        appearance: Appearance,
    ) -> Self {
        let SegmentRowControls {
            controls,
            menu: popup_menu,
            source: popup_source_id,
            row: popup_row,
        } = menu;
        let has_icon = icon.is_some();
        let content: Box<dyn Widget<SplitsEditorAction>> = if let Some(icon) = icon {
            Box::new(
                Align::new(Image::new(icon).with_style(ImageStyle {
                    max_width: Some(20.0),
                    max_height: Some(20.0),
                    ..ImageStyle::default()
                }))
                .horizontal(HorizontalAlign::Center)
                .vertical(VerticalAlign::Center),
            )
        } else {
            Box::new(
                Align::new(TextBlock::new(
                    "",
                    TextBlockStyle {
                        font_size: FONT_SIZE_CONTROL,
                        color: appearance.text_color(),
                        wrap: false,
                        ..appearance.body_text_style()
                    },
                ))
                .horizontal(HorizontalAlign::Center)
                .vertical(VerticalAlign::Center),
            )
        };

        Self {
            target: {
                let target = MenuTarget::new(
                    resolve(Label::SetSegmentIcon, language.get()),
                    appearance.button_style(),
                );

                if has_icon {
                    target.open_on_primary_click()
                } else {
                    target
                }
            },
            popups: controls.popups,
            index,
            language,
            has_icon,
            has_explicit_icon,
            content,
            popup_menu,
            popup_source_id,
            popup_row,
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

impl Widget<SplitsEditorAction> for SegmentIconCellWidget {
    fn handle_event(&mut self, event: Event<'_>) -> Update<SplitsEditorAction> {
        let mut update = self.content.handle_event(event.clone());
        let (changed, invocation) = self.target.handle_event(&event);
        update.needs_redraw |= changed;

        if let Some(invocation) = invocation {
            self.popup_menu.set_entries(build_segment_icon_menu_entries(
                self.has_explicit_icon,
                self.language.get(),
            ));
            *self.popup_row.borrow_mut() = Some(self.index);

            update.needs_redraw |= invocation.open(
                &self.popup_menu,
                self.popup_source_id.clone(),
                210.0,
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
            Event::MouseInput {
                state: ElementState::Pressed,
                button,
                position: Some(position),
                ..
            } if self.hit_test(position) && !self.has_icon && button == MouseButton::Left => {
                return Update::redraw_with(
                    SplitsEditorCommand::Segments(SegmentCommand::ChooseSegmentIcon(self.index))
                        .with_language(&self.language),
                );
            }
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
        if self.has_explicit_icon {
            self.content.draw(canvas, fonts, caret_visible)?;
        } else {
            let save_count = canvas.save_layer_alpha(self.rect, 128);
            let result = self.content.draw(canvas, fonts, caret_visible);
            canvas.restore_to_count(save_count);
            result?;
        }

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
