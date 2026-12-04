//! Metadata input chrome, game-icon card and the editor's metadata row layout.
//!
//! The metadata component owns retained inputs and synchronization; segment and
//! auto-splitter workflows are independent. Callers supply localized chrome, a resolved language
//! for the icon placeholder and UI-thread fonts; shared field handles retain drafts.
//! Field styles capture at model creation; the icon card captures the caller's
//! appearance at view reconstruction. System caret width refreshes in place;
//! editing state and the remaining captured field style stay with the models.

pub mod fields;

use crate::{
    localization::{Label, LanguageHandle, resolve, text_input_action_labels},
    ui::{
        editor_controls::{
            EditorControls, fixed_size::FixedSize, image_target::ImageTarget,
            images::decode_cached_icon,
        },
        windows::editors::splits::{
            metadata::fields::{
                default_category_suggestions, set_metadata_input_suggestions,
                sync_metadata_text_input,
            },
            shell::{
                action::{IconTarget, SplitsEditorAction, SplitsEditorCommand},
                layout::{SPLITS_EDITOR_COLUMN_GAP, SPLITS_EDITOR_COLUMN_WIDTH},
                style::{
                    metadata_icon_card_style, metadata_input_row_table_style,
                    metadata_text_input_style, no_game_icon_text_style,
                },
            },
        },
    },
};
use livesplit_core::{
    Lang, RunEditor, TimeSpan, run::editor::State as RunEditorState, settings::ImageCache,
};
use livesplit_gui::{
    AccessibilityBuilder, EditingContext, FontContext, FrameRequest, GuiResult, PopupSourceId,
    PopupValue,
    accesskit::{ActionRequest, NodeId},
    graphics::{Canvas, Image as RasterImage, Point, Rect},
    input::CursorIcon,
    text_input::{
        TextInput as TextInputModel, TextInputCaption, TextInputContent, TextInputStatus,
        TextInputStyle, TextInputSuggestion,
    },
    theme::Appearance,
    widgets::{
        Align, Card, Column, Event, FlexProperties, Flexible, HorizontalAlign, Image, ImageStyle,
        Measure, MenuTarget, PopupMenuEntry, PopupMenuHandle, Row, Spacer, SuggestionOrder,
        SuggestionPopup, Table, TextBlock, TextInputChrome, TextInputHandle, Update, VerticalAlign,
        Widget,
    },
};
use std::{cell::RefCell, mem, rc::Rc};

#[derive(Clone)]
pub struct MetadataFieldChrome {
    pub label: &'static str,
    pub style: TextInputStyle,
    pub invalid: bool,
    /// Localized correction supplied by the metadata view for numeric fields.
    validation_hint: Option<&'static str>,
    pub stored_value: Rc<RefCell<String>>,
    pub suggestions: Rc<RefCell<Vec<String>>>,
    pub suggestion_order: SuggestionOrder,
    /// Localized progress or failure for the field's source of suggestions.
    pub status: Option<MetadataFieldStatus>,
    /// Set when the user activates a failed status's retry button. The
    /// window takes it after the event and restarts the work.
    pub retry_requested: bool,
}

/// Localized text for a metadata field's status (see [`TextInputStatus`]).
#[derive(Clone, PartialEq, Eq)]
pub enum MetadataFieldStatus {
    Busy { description: String },
    Failed { description: String, retry: String },
}

impl TextInputChrome for MetadataFieldChrome {
    fn caption(&self) -> TextInputCaption<'_> {
        TextInputCaption::Label(self.label)
    }

    fn validation_error(&self) -> Option<&str> {
        self.validation_hint.filter(|_| self.invalid)
    }

    fn suggestion_order(&self) -> SuggestionOrder {
        self.suggestion_order
    }

    fn style(&self, _input: &TextInputModel) -> TextInputStyle {
        let mut style = self.style.clone();
        style.invalid = self.invalid;
        style
    }

    fn on_blur(&mut self, input: &mut TextInputModel) -> bool {
        if !self.invalid {
            return false;
        }

        self.invalid = false;
        input.set_text_and_reset_history(self.stored_value.borrow().clone());
        true
    }

    fn status(&self, _input: &TextInputModel) -> Option<TextInputStatus<'_>> {
        self.status.as_ref().map(|status| match status {
            MetadataFieldStatus::Busy { description } => TextInputStatus::Busy { description },
            MetadataFieldStatus::Failed { description, retry } => {
                TextInputStatus::Failed { description, retry }
            }
        })
    }

    fn retry_status(&mut self, _input: &mut TextInputModel) -> bool {
        self.retry_requested = true;
        false
    }

    fn suggestion_popup(&self, _: &TextInputModel) -> Option<SuggestionPopup> {
        // The two name fields retain their role even before catalogue results
        // arrive. Offset and attempts are numeric inputs with no suggestions.
        (self.style.content == TextInputContent::Text).then(|| SuggestionPopup::List {
            has_items: !self.suggestions.borrow().is_empty(),
        })
    }

    fn suggestions(&self, _input: &TextInputModel) -> Option<Vec<TextInputSuggestion>> {
        let suggestions = self.suggestions.borrow();

        if suggestions.is_empty() {
            return None;
        }

        Some(
            suggestions
                .iter()
                .cloned()
                .map(|value| TextInputSuggestion {
                    value,
                    tooltip: None,
                })
                .collect(),
        )
    }
}

/// Shared metadata models, independent of the widgets rebuilt around them.
#[derive(Clone)]
pub struct MetadataInputHandles {
    pub game_name: TextInputHandle<MetadataFieldChrome>,
    pub category_name: TextInputHandle<MetadataFieldChrome>,
    pub offset: TextInputHandle<MetadataFieldChrome>,
    pub attempts: TextInputHandle<MetadataFieldChrome>,
}

pub fn build_splits_editor_metadata_section(
    game_icon: Option<RasterImage>,
    game_icon_menu: PopupMenuHandle,
    game_icon_menu_source: PopupSourceId,
    inputs: MetadataInputHandles,
    language: LanguageHandle,
    appearance: Appearance,
    controls: &EditorControls,
) -> Row<SplitsEditorAction> {
    let lang = language.get();
    // Each mount installs the current language's explanations, including
    // when a language switch keeps the same invalid draft and undo history.
    for (field, hint) in [
        (&inputs.offset, Label::InvalidTimerOffset),
        (&inputs.attempts, Label::InvalidAttemptCount),
    ] {
        field.with_field_mut(|field| field.data.validation_hint = Some(resolve(hint, lang)));
    }

    Row::new()
        .spacing(SPLITS_EDITOR_COLUMN_GAP)
        .vertical_align(VerticalAlign::Start)
        .push(FixedSize::new(
            ImageTarget::new(
                game_icon_card(
                    game_icon,
                    game_icon_menu,
                    game_icon_menu_source,
                    lang,
                    appearance,
                    &controls.popups,
                ),
                move |path| {
                    SplitsEditorCommand::DropIcon(IconTarget::Game, path.to_owned())
                        .with_language(&language)
                },
            ),
            SPLITS_EDITOR_COLUMN_WIDTH,
            SPLITS_EDITOR_COLUMN_WIDTH,
        ))
        .push(
            Flexible::new(
                Column::new()
                    .spacing(12.0)
                    .push(metadata_input_row(
                        inputs.game_name,
                        inputs.offset,
                        lang,
                        appearance,
                        controls,
                    ))
                    .push(Flexible::new(Spacer::new(0.0)).grow(1.0).min_height(0.0))
                    .push(metadata_input_row(
                        inputs.category_name,
                        inputs.attempts,
                        lang,
                        appearance,
                        controls,
                    )),
            )
            .grow(1.0)
            .min_height(SPLITS_EDITOR_COLUMN_WIDTH),
        )
}

fn metadata_input_row(
    left: TextInputHandle<MetadataFieldChrome>,
    right: TextInputHandle<MetadataFieldChrome>,
    lang: Lang,
    appearance: Appearance,
    controls: &EditorControls,
) -> Table<SplitsEditorAction> {
    Table::with_style(metadata_input_row_table_style())
        .for_layout_only()
        .push_row(
            controls
                .retained_input(left)
                .with_action_tooltips(text_input_action_labels(lang), appearance.tooltip_style()),
            controls.retained_input(right),
        )
}

fn game_icon_card(
    game_icon: Option<RasterImage>,
    popup_menu: PopupMenuHandle,
    popup_source_id: PopupSourceId,
    lang: Lang,
    appearance: Appearance,
    popups: &livesplit_gui::PopupCommandProducer,
) -> GameIconCardWidget {
    let card = if let Some(game_icon) = game_icon {
        Card::with_style(
            Align::new(Image::new(game_icon).with_style(ImageStyle {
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
            Align::new(TextBlock::new(
                resolve(Label::NoGameIcon, lang),
                no_game_icon_text_style(appearance),
            ))
            .horizontal(HorizontalAlign::Center)
            .vertical(VerticalAlign::Center),
            metadata_icon_card_style(appearance),
        )
    };

    GameIconCardWidget::new(card, popup_menu, popup_source_id, popups, lang, appearance)
}

struct GameIconCardWidget {
    target: MenuTarget,
    card: Card<SplitsEditorAction>,
    popup_menu: PopupMenuHandle,
    bounds: Rect,
    hovered: bool,
}

impl GameIconCardWidget {
    fn new(
        card: Card<SplitsEditorAction>,
        popup_menu: PopupMenuHandle,
        popup_source_id: PopupSourceId,
        popups: &livesplit_gui::PopupCommandProducer,
        lang: Lang,
        appearance: Appearance,
    ) -> Self {
        Self {
            target: MenuTarget::new(
                resolve(Label::ChooseGameIconTitle, lang),
                appearance.button_style(),
                popup_source_id,
                popups,
            )
            .open_on_primary_click(),
            card,
            popup_menu,
            bounds: Rect::from_xywh(0.0, 0.0, 0.0, 0.0),
            hovered: false,
        }
    }

    fn hit_test(&self, point: Point) -> bool {
        self.bounds.contains_point_inclusive(point)
    }
}

impl Widget<SplitsEditorAction> for GameIconCardWidget {
    fn handle_event(&mut self, event: Event<'_>) -> Update<SplitsEditorAction> {
        let mut update = self.card.handle_event(event.clone());
        if let Some(invocation) = self.target.update(&event, &mut update) {
            update.needs_redraw |= self.target.open(invocation, &self.popup_menu, 180.0);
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

    fn flex_properties(&self) -> FlexProperties {
        self.card.flex_properties()
    }

    fn append_accessibility(
        &self,
        builder: &mut AccessibilityBuilder,
        path: &mut Vec<usize>,
        nodes: &mut Vec<NodeId>,
    ) {
        let mut children = Vec::new();
        path.push(0);
        self.card.append_accessibility(builder, path, &mut children);
        path.pop();
        self.target
            .append_accessibility_with_children(builder, path, nodes, children);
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
        self.card.frame_request().merge(self.target.frame_request())
    }

    fn measure(&mut self, fonts: &FontContext, available_width: f32) -> GuiResult<Measure> {
        self.card.measure(fonts, available_width)
    }

    fn layout(&mut self, fonts: &FontContext, rect: Rect) -> GuiResult<()> {
        self.bounds = rect;
        self.target.set_bounds(rect);
        self.card.layout(fonts, rect)
    }

    fn draw(&mut self, canvas: &Canvas, fonts: &FontContext, caret_visible: bool) -> GuiResult<()> {
        self.card.draw(canvas, fonts, caret_visible)?;
        self.target.draw_focus(canvas);
        Ok(())
    }

    fn ime_allowed(&self) -> bool {
        self.card.ime_allowed()
    }

    fn ime_cursor_area(&self) -> Option<livesplit_gui::ImeCursorArea> {
        self.card.ime_cursor_area()
    }

    fn contains_focused_text(&self, position: Point) -> bool {
        self.card.contains_focused_text(position)
    }

    fn editing(&self) -> Option<EditingContext> {
        self.card.editing()
    }

    fn focused_rect(&self) -> Option<Rect> {
        self.target.focused_rect()
    }

    fn cursor_icon(&self) -> CursorIcon {
        if self.hovered {
            CursorIcon::Pointer
        } else {
            self.card.cursor_icon()
        }
    }
}

pub fn metadata_text_input_handle(
    label: &'static str,
    text: String,
    content: TextInputContent,
    appearance: Appearance,
) -> TextInputHandle<MetadataFieldChrome> {
    TextInputHandle::new(
        MetadataFieldChrome {
            label,
            style: metadata_text_input_style(content, appearance),
            invalid: false,
            validation_hint: None,
            stored_value: Rc::new(RefCell::new(text.clone())),
            suggestions: Rc::new(RefCell::new(Vec::new())),
            suggestion_order: SuggestionOrder::Similarity,
            status: None,
            retry_requested: false,
        },
        text,
        false,
    )
}

#[derive(Clone, Copy)]
pub enum GameIconMenuAction {
    SetIcon,
    RemoveIcon,
}

impl GameIconMenuAction {
    pub const fn id(self) -> usize {
        match self {
            Self::SetIcon => 0,
            Self::RemoveIcon => 1,
        }
    }

    pub const fn from_id(id: usize) -> Option<Self> {
        match id {
            0 => Some(Self::SetIcon),
            1 => Some(Self::RemoveIcon),
            _ => None,
        }
    }
}

pub fn build_game_icon_menu_entries(has_game_icon: bool, lang: Lang) -> Vec<PopupMenuEntry> {
    let mut entries = vec![PopupMenuEntry::action(
        GameIconMenuAction::SetIcon.id(),
        resolve(Label::SetIcon, lang),
    )];

    if has_game_icon {
        entries.push(PopupMenuEntry::action(
            GameIconMenuAction::RemoveIcon.id(),
            resolve(Label::RemoveIcon, lang),
        ));
    }

    entries
}

/// Retained metadata drafts, validation and game-icon popup ownership.
/// The controller supplies the domain editor/snapshot; this state never owns a window.
pub struct MetadataEditor {
    pub game_icon_menu: PopupMenuHandle,
    pub game_icon_menu_source: PopupSourceId,
    pub game_name: TextInputHandle<MetadataFieldChrome>,
    pub category_name: TextInputHandle<MetadataFieldChrome>,
    pub offset: TextInputHandle<MetadataFieldChrome>,
    pub attempts: TextInputHandle<MetadataFieldChrome>,
}

impl MetadataEditor {
    /// The game, category, timer offset and attempt fields and the game icon
    /// menu, filled from the run as the editor opened it.
    pub fn new(
        state: &RunEditorState,
        image_cache: &ImageCache,
        lang: Lang,
        appearance: Appearance,
    ) -> Self {
        let game_icon_menu = PopupMenuHandle::new(build_game_icon_menu_entries(
            decode_cached_icon(image_cache, &state.icon).is_some(),
            lang,
        ));

        let game_name = metadata_text_input_handle(
            resolve(Label::Game, lang),
            state.game.clone(),
            TextInputContent::Text,
            appearance,
        );

        let category_name = metadata_text_input_handle(
            resolve(Label::Category, lang),
            state.category.clone(),
            TextInputContent::Text,
            appearance,
        );

        // Every category stays visible. Query-dependent ranking would move the
        // whole menu whenever another category is selected, so keep it alphabetical.
        category_name.with_field_mut(|field| {
            field.data.suggestion_order = SuggestionOrder::Alphabetical;
        });
        set_metadata_input_suggestions(&category_name, default_category_suggestions());

        let offset = metadata_text_input_handle(
            resolve(Label::StartTimerAt, lang),
            state.offset.clone(),
            TextInputContent::Number,
            appearance,
        );

        let attempts = metadata_text_input_handle(
            resolve(Label::Attempts, lang),
            state.attempts.to_string(),
            TextInputContent::Number,
            appearance,
        );

        attempts.with_field_mut(|field| field.input.set_numeric_input(true));

        Self {
            game_icon_menu,
            game_icon_menu_source: PopupSourceId::new(),
            game_name,
            category_name,
            offset,
            attempts,
        }
    }

    pub fn icon_action(&self, result: &livesplit_gui::PopupResult) -> Option<GameIconMenuAction> {
        let PopupValue::Menu(id) = result.for_source(&self.game_icon_menu_source)? else {
            return None;
        };

        GameIconMenuAction::from_id(id)
    }

    pub fn sync_metadata_inputs_from_editor(&self, state: &RunEditorState) {
        sync_metadata_text_input(&self.game_name, &state.game);
        sync_metadata_text_input(&self.category_name, &state.category);
        sync_metadata_text_input(&self.offset, &state.offset);
        sync_metadata_text_input(&self.attempts, &state.attempts.to_string());
    }

    pub fn sync_numeric_inputs(&self, editor: &mut RunEditor, lang: Lang) -> bool {
        let offset_changed = sync_number(
            &self.offset,
            editor.offset(),
            |text| TimeSpan::parse(text, lang),
            |offset| editor.set_offset(offset),
        );
        let attempts_changed = sync_number(
            &self.attempts,
            editor.attempt_count(),
            str::parse,
            |attempts| editor.set_attempt_count(attempts),
        );

        offset_changed || attempts_changed
    }
}

/// Compare the spelling first. The displayed offset may have fewer decimals
/// than the saved run or belong to the previous UI language. Only an edit to
/// the field supplies a new number. Core setters mark the run modified, so
/// equivalent spellings update the blur fallback without invoking a setter.
fn sync_number<T: PartialEq, E>(
    handle: &TextInputHandle<MetadataFieldChrome>,
    current: T,
    parse: impl FnOnce(&str) -> Result<T, E>,
    set: impl FnOnce(T),
) -> bool {
    handle.with_field_mut(|field| {
        let text = field.input.text();
        let mut accepted = field.data.stored_value.borrow_mut();
        if text == accepted.as_str() {
            return mem::take(&mut field.data.invalid);
        }

        // A pasted number may include surrounding whitespace. Trim only the
        // parser's view, keeping the accepted spelling for editing and blur.
        let Ok(value) = parse(text.trim()) else {
            return !mem::replace(&mut field.data.invalid, true);
        };

        text.clone_into(&mut accepted);
        let was_invalid = mem::take(&mut field.data.invalid);
        if value == current {
            return was_invalid;
        }

        set(value);
        true
    })
}
