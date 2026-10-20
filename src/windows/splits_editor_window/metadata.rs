//! Metadata input chrome, game-icon card and the editor's metadata row layout.
//!
//! Input handles and synchronization stay with the editor; segment and auto-splitter
//! workflows are independent. Callers supply localized chrome, a resolved language
//! for the icon placeholder and UI-thread fonts; shared field handles retain drafts.
//! Field styles capture at model creation; the icon card captures the caller's
//! appearance at view reconstruction, without altering those retained models.

use super::*;
use crate::localization::resolve;
use livesplit_gui::FrameRequest;

#[derive(Clone)]
pub(super) struct MetadataFieldChrome {
    pub(super) label: &'static str,
    pub(super) placeholder: &'static str,
    pub(super) style: TextInputStyle,
    pub(super) invalid: bool,
    pub(super) stored_value: Rc<RefCell<String>>,
    pub(super) suggestions: Rc<RefCell<Vec<String>>>,
}

impl TextInputChrome for MetadataFieldChrome {
    fn label(&self) -> &str {
        self.label
    }

    fn placeholder(&self) -> &str {
        self.placeholder
    }

    fn style(&self, _input: &TextInput) -> TextInputStyle {
        let mut style = self.style.clone();
        style.invalid = self.invalid;
        style
    }

    fn on_blur(&mut self, input: &mut TextInput) -> bool {
        if !self.invalid {
            return false;
        }

        self.invalid = false;
        input.set_text_and_reset_history(self.stored_value.borrow().clone());
        true
    }

    fn suggestions(
        &self,
        _input: &TextInput,
    ) -> Option<Vec<livesplit_gui::text_input::TextInputSuggestion>> {
        let suggestions = self.suggestions.borrow();
        if suggestions.is_empty() {
            return None;
        }

        Some(
            suggestions
                .iter()
                .cloned()
                .map(|value| livesplit_gui::text_input::TextInputSuggestion {
                    value,
                    tooltip: None,
                })
                .collect(),
        )
    }
}

/// Shared metadata models, independent of the widgets rebuilt around them.
#[derive(Clone)]
pub(super) struct MetadataInputHandles {
    pub(super) game_name: TextInputHandle<MetadataFieldChrome>,
    pub(super) category_name: TextInputHandle<MetadataFieldChrome>,
    pub(super) offset: TextInputHandle<MetadataFieldChrome>,
    pub(super) attempts: TextInputHandle<MetadataFieldChrome>,
}

pub(super) fn build_splits_editor_metadata_section(
    game_icon: Option<SkiaImage>,
    game_icon_menu: PopupMenuHandle,
    game_icon_menu_source: PopupSourceId,
    inputs: MetadataInputHandles,
    lang: Lang,
    appearance: Appearance,
    popups: &livesplit_gui::PopupCommandProducer,
) -> Row<SplitsEditorAction> {
    Row::new()
        .spacing(SPLITS_EDITOR_COLUMN_GAP)
        .vertical_align(VerticalAlign::Start)
        .push(FixedSize::new(
            game_icon_card(
                game_icon,
                game_icon_menu,
                game_icon_menu_source,
                lang,
                appearance,
                popups,
            ),
            SPLITS_EDITOR_COLUMN_WIDTH,
            SPLITS_EDITOR_COLUMN_WIDTH,
        ))
        .push(
            Flexible::new(
                Column::new()
                    .spacing(12.0)
                    .push(metadata_input_row(inputs.game_name, inputs.offset, popups))
                    .push(Flexible::new(Spacer::new(0.0)).grow(1.0).min_height(0.0))
                    .push(metadata_input_row(
                        inputs.category_name,
                        inputs.attempts,
                        popups,
                    )),
            )
            .grow(1.0)
            .min_height(SPLITS_EDITOR_COLUMN_WIDTH),
        )
}

fn metadata_input_row(
    left: TextInputHandle<MetadataFieldChrome>,
    right: TextInputHandle<MetadataFieldChrome>,
    popups: &livesplit_gui::PopupCommandProducer,
) -> Table<SplitsEditorAction> {
    Table::with_style(metadata_input_row_table_style()).push_row(
        TextInputWidget::new(left, popups),
        TextInputWidget::new(right, popups),
    )
}

fn game_icon_card(
    game_icon: Option<SkiaImage>,
    popup_menu: PopupMenuHandle,
    popup_source_id: PopupSourceId,
    lang: Lang,
    appearance: Appearance,
    popups: &livesplit_gui::PopupCommandProducer,
) -> GameIconCardWidget {
    let card = if let Some(game_icon) = game_icon {
        Card::with_style(
            Align::new(ImageWidget::new(game_icon).with_style(ImageStyle {
                max_width: Some(136.0),
                max_height: Some(136.0),
                ..ImageStyle::default()
            }))
            .horizontal(HorizontalAlign::Center)
            .vertical(VerticalAlign::Center),
            metadata_icon_card_style(appearance),
        )
    } else {
        Card::with_style(
            Align::new(TextBlockWidget::new(
                resolve(Label::NoGameIcon, lang),
                no_game_icon_text_style(appearance),
            ))
            .horizontal(HorizontalAlign::Center)
            .vertical(VerticalAlign::Center),
            metadata_icon_card_style(appearance),
        )
    };

    GameIconCardWidget::new(card, popup_menu, popup_source_id, popups)
}

struct GameIconCardWidget {
    card: Card<SplitsEditorAction>,
    popup_menu: PopupMenuHandle,
    popup_source_id: PopupSourceId,
    bounds: Rect,
    hovered: bool,
    popups: livesplit_gui::PopupCommandProducer,
}

impl GameIconCardWidget {
    fn new(
        card: Card<SplitsEditorAction>,
        popup_menu: PopupMenuHandle,
        popup_source_id: PopupSourceId,
        popups: &livesplit_gui::PopupCommandProducer,
    ) -> Self {
        Self {
            card,
            popup_menu,
            popup_source_id,
            bounds: Rect::from_xywh(0.0, 0.0, 0.0, 0.0),
            hovered: false,
            popups: popups.clone(),
        }
    }

    fn hit_test(&self, point: Point) -> bool {
        point.x >= self.bounds.left
            && point.x <= self.bounds.right
            && point.y >= self.bounds.top
            && point.y <= self.bounds.bottom
    }
}

impl Widget<SplitsEditorAction> for GameIconCardWidget {
    fn handle_event(&mut self, event: WidgetEvent<'_>) -> WidgetUpdate<SplitsEditorAction> {
        let mut update = self.card.handle_event(event.clone());

        match event {
            WidgetEvent::CursorMoved { position, .. }
            | WidgetEvent::PointerPosition { position } => {
                let hovered = self.hit_test(position);
                if hovered != self.hovered {
                    self.hovered = hovered;
                    update.needs_redraw = true;
                }
            }
            WidgetEvent::CursorLeft if self.hovered => {
                self.hovered = false;
                update.needs_redraw = true;
            }
            WidgetEvent::CursorLeft => {}
            WidgetEvent::MouseInput {
                state: ElementState::Pressed,
                button,
                position: Some(position),
                window,
            } if matches!(button, MouseButton::Left | MouseButton::Right)
                && self.hit_test(position) =>
            {
                update.needs_redraw |= open_popup_menu(
                    window,
                    self.popup_source_id.clone(),
                    self.popup_menu.clone(),
                    position,
                    180.0,
                    &self.popups,
                );
            }
            _ => {}
        }

        update
    }

    fn flex_properties(&self) -> livesplit_gui::widgets::FlexProperties {
        self.card.flex_properties()
    }

    fn append_accessibility(
        &self,
        builder: &mut AccessibilityBuilder,
        path: &mut Vec<usize>,
        nodes: &mut Vec<livesplit_gui::accesskit::NodeId>,
    ) {
        self.card.append_accessibility(builder, path, nodes);
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> WidgetUpdate<SplitsEditorAction> {
        self.card.handle_accessibility_action(path, request)
    }

    fn has_focus(&self) -> bool {
        self.card.has_focus()
    }

    fn clear_focus(&mut self) -> bool {
        self.card.clear_focus()
    }

    fn focus_first(&mut self) -> bool {
        self.card.focus_first()
    }

    fn focus_last(&mut self) -> bool {
        self.card.focus_last()
    }

    fn advance_focus_within(&mut self, backwards: bool) -> bool {
        self.card.advance_focus_within(backwards)
    }

    fn frame_request(&self) -> FrameRequest {
        self.card.frame_request()
    }

    fn measure(&mut self, fonts: &FontContext, available_width: f32) -> GuiResult<WidgetMeasure> {
        self.card.measure(fonts, available_width)
    }

    fn layout(&mut self, fonts: &FontContext, rect: Rect) -> GuiResult<()> {
        self.bounds = rect;
        self.card.layout(fonts, rect)
    }

    fn draw(&mut self, canvas: &Canvas, fonts: &FontContext, caret_visible: bool) -> GuiResult<()> {
        self.card.draw(canvas, fonts, caret_visible)
    }

    fn ime_allowed(&self) -> bool {
        self.card.ime_allowed()
    }

    fn ime_cursor_area(&self) -> Option<livesplit_gui::ImeCursorArea> {
        self.card.ime_cursor_area()
    }

    fn focused_rect(&self) -> Option<Rect> {
        self.card.focused_rect()
    }

    fn cursor_icon(&self) -> CursorIcon {
        if self.hovered {
            CursorIcon::Pointer
        } else {
            self.card.cursor_icon()
        }
    }
}

pub(super) fn metadata_text_input_handle(
    label: &'static str,
    placeholder: &'static str,
    text: String,
    align_end: bool,
    appearance: Appearance,
) -> TextInputHandle<MetadataFieldChrome> {
    metadata_text_input_handle_with_style(
        label,
        placeholder,
        text,
        metadata_text_input_style(align_end, appearance),
    )
}

pub(super) fn metadata_text_input_handle_with_style(
    label: &'static str,
    placeholder: &'static str,
    text: String,
    style: TextInputStyle,
) -> TextInputHandle<MetadataFieldChrome> {
    TextInputHandle::new(
        MetadataFieldChrome {
            label,
            placeholder,
            style,
            invalid: false,
            stored_value: Rc::new(RefCell::new(text.clone())),
            suggestions: Rc::new(RefCell::new(Vec::new())),
        },
        text,
        false,
    )
}
