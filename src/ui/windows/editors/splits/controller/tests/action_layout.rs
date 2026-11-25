//! Localized editor-column alignment, minimum size and overflow reachability.
//!
//! Real metadata, actions, footer and focus routing run on CPU without native
//! windows. A content probe observes the tab panel's placement; a one-pixel paint
//! strip observes overflow chrome in the gap without exposing toolkit internals.

use crate::{
    localization::{Label, LiveLanguage, SUPPORTED_LANGUAGES, resolve},
    ui::windows::{
        WindowContent, WindowWidget,
        editors::splits::{
            SplitsEditorWindow,
            auto_splitter::AutoSplitterCommand,
            comparisons::ComparisonsCommand,
            controller::tests::window_with_appearance,
            segments::SegmentCommand,
            shell::{
                action::{SplitsEditorAction, SplitsEditorCommand, SplitsEditorTab},
                layout::{
                    SPLITS_EDITOR_COLUMN_GAP, SPLITS_EDITOR_COLUMN_WIDTH, SPLITS_EDITOR_MIN_HEIGHT,
                    SPLITS_EDITOR_MIN_WIDTH, side_button,
                },
                style::{splits_editor_body_style, splits_editor_side_button_style},
            },
            variables::VariablesCommand,
        },
    },
};
use livesplit_core::Lang;
use livesplit_gui::{
    AccessibilityTreeState, FontContext, GuiResult,
    accesskit::{
        Action, ActionRequest, HasPopup, NodeId, Rect as AccesskitRect, Role, TreeId, TreeUpdate,
    },
    dpi::PhysicalPosition,
    graphics::{AlphaType, Canvas, ColorType, ImageInfo, Point, Rect, surfaces, text::FontMgr},
    input::{MouseScrollDelta, ScrollSource, TouchPhase},
    theme::Appearance,
    widgets::{self, ButtonData, Column, Event, Measure, Update, Widget},
};
use std::{cell::Cell, rc::Rc};

// Logical client dimensions: the old normal/minimum sizes must still lay out
// correctly when a compositor forces them below the new supported minimum.
const FORCED_SIZES: [(f32, f32); 2] = [(800.0, 600.0), (500.0, 550.0)];
const ACTION_TOP_PADDING: f64 = 30.0;
const FOOTER_VERTICAL_PADDING: f64 = 16.0;
const MANY_ACTIONS: usize = 20;
// A wheel gesture reaches either end regardless of translated button heights.
// Pixel deltas scroll at once on every platform; whole wheel notches may glide
// over later frames (see the GUI's wheel policy), which this layout test does
// not drive.
const SCROLL_TO_END_PIXELS: f64 = 100_000.0;

fn side_commands() -> [SplitsEditorCommand; 14] {
    [
        SplitsEditorCommand::Segments(SegmentCommand::InsertSegmentAbove),
        SplitsEditorCommand::Segments(SegmentCommand::InsertSegmentBelow),
        SplitsEditorCommand::Segments(SegmentCommand::RemoveSegments),
        SplitsEditorCommand::Segments(SegmentCommand::MoveSegmentsUp),
        SplitsEditorCommand::Segments(SegmentCommand::MoveSegmentsDown),
        SplitsEditorCommand::Segments(SegmentCommand::CreateGroup),
        SplitsEditorCommand::Segments(SegmentCommand::RemoveGroup),
        SplitsEditorCommand::Comparisons(ComparisonsCommand::OpenComparisonsMenu),
        SplitsEditorCommand::Comparisons(ComparisonsCommand::OpenCleaningMenu),
        SplitsEditorCommand::Variables(VariablesCommand::OpenAddVariablePrompt),
        SplitsEditorCommand::AutoSplitter(AutoSplitterCommand::DownloadAutoSplitter),
        SplitsEditorCommand::AutoSplitter(AutoSplitterCommand::DeactivateAutoSplitter),
        SplitsEditorCommand::AutoSplitter(AutoSplitterCommand::CancelAutoSplitterDownload),
        SplitsEditorCommand::AutoSplitter(AutoSplitterCommand::AutoSplitterWebsite(
            "https://example.org/".into(),
        )),
    ]
}

#[test]
fn side_labels_wrap_within_the_shared_square_icon_width() {
    let fonts = FontContext::new(FontMgr::new());
    let mut wrapped = 0;

    for &lang in SUPPORTED_LANGUAGES {
        let language = LiveLanguage::new(lang);

        for appearance in [Appearance::Dark, Appearance::Light] {
            for command in side_commands() {
                let action = command.clone().with_language(&language.reader());
                let mut style = splits_editor_side_button_style(appearance);
                style.min_width = 0.0;
                let intrinsic = widgets::measure_button(&fonts, &style, action.label());
                let mut button = side_button(command, &language.reader(), appearance);
                let measure = button.measure(&fonts, SPLITS_EDITOR_COLUMN_WIDTH).unwrap();
                assert_eq!(measure.width, SPLITS_EDITOR_COLUMN_WIDTH);

                if intrinsic.width > SPLITS_EDITOR_COLUMN_WIDTH {
                    assert!(
                        measure.height > intrinsic.height,
                        "{}: {}",
                        lang.name(),
                        action.label()
                    );

                    wrapped += 1;
                } else {
                    assert_eq!(measure.height, intrinsic.height);
                }
            }
        }
    }

    assert!(
        wrapped > 0,
        "fixtures include translations requiring another line"
    );
}

struct ContentBounds(Rc<Cell<Rect>>);

impl Widget<SplitsEditorAction> for ContentBounds {
    fn handle_event(&mut self, _: Event<'_>) -> Update<SplitsEditorAction> {
        Update::none()
    }

    fn measure(&mut self, _: &FontContext, _: f32) -> GuiResult<Measure> {
        Ok(Measure {
            width: 0.0,
            height: 0.0,
        })
    }

    fn layout(&mut self, _: &FontContext, rect: Rect) -> GuiResult<()> {
        self.0.set(rect);
        Ok(())
    }

    fn draw(&mut self, _: &Canvas, _: &FontContext, _: bool) -> GuiResult<()> {
        Ok(())
    }
}

fn fixture(
    lang: Lang,
    appearance: Appearance,
    tab: SplitsEditorTab,
) -> (SplitsEditorWindow, Rc<Cell<Rect>>) {
    let language = LiveLanguage::new(lang);
    let mut editor = window_with_appearance(&language, appearance);
    editor.shell.active_tab = tab;
    editor.rebuild_root();

    // Exercise every action's focus contract independently of the current run's
    // selection. No activation is sent to the domain controller in these tests.
    for handle in [
        &editor.segments.action_buttons.remove,
        &editor.segments.action_buttons.move_up,
        &editor.segments.action_buttons.move_down,
        &editor.segments.action_buttons.create_group,
        &editor.segments.action_buttons.remove_group,
    ] {
        handle.set(true);
    }

    let bounds = Rc::new(Cell::new(Rect::new_empty()));
    editor
        .shell
        .editor_panel
        .set_child(ContentBounds(bounds.clone()));
    (editor, bounds)
}

fn tree(
    editor: &mut SplitsEditorWindow,
    fonts: &FontContext,
    size: (f32, f32),
) -> AccessibilityTreeState {
    editor
        .accessibility_tree("fixture", fonts, size.0, size.1)
        .unwrap()
}

fn labeled_bounds(update: &TreeUpdate, role: Role, label: Label, lang: Lang) -> AccesskitRect {
    update
        .nodes
        .iter()
        .find(|(_, node)| node.role() == role && node.label() == Some(resolve(label, lang)))
        .unwrap()
        .1
        .bounds()
        .unwrap()
}

fn actions(update: &TreeUpdate, lang: Lang) -> Vec<(NodeId, AccesskitRect)> {
    let left = f64::from(splits_editor_body_style(Appearance::Dark).padding.left);
    update
        .nodes
        .iter()
        .filter_map(|(id, node)| {
            let bounds = node.bounds()?;
            // The metadata icon shares this column and is now a named button.
            // This fixture measures only actions in the scrolling rail.
            (matches!(node.role(), Role::Button | Role::Link)
                && bounds.x0 == left
                && node.label() != Some(resolve(Label::ChooseGameIconTitle, lang)))
            .then_some((*id, bounds))
        })
        .collect()
}

fn body_bottom(update: &TreeUpdate, lang: Lang) -> f64 {
    labeled_bounds(update, Role::Button, Label::Ok, lang).y0 - FOOTER_VERTICAL_PADDING
}

fn assert_alignment(update: &TreeUpdate, panel: Rect, lang: Lang) {
    let side = actions(update, lang);
    let column = side.first().unwrap().1;

    for label in [Label::Game, Label::Category] {
        let field = labeled_bounds(update, Role::EditableComboBox, label, lang);

        assert_eq!(
            field.x0,
            f64::from(panel.left),
            "{} metadata/tab edge",
            lang.name()
        );

        // The icon occupies the fixed metadata column immediately before this
        // gap. This checks the actual two-row geometry, not preferred widths.
        assert_eq!(
            field.x0 - column.x0 - f64::from(SPLITS_EDITOR_COLUMN_GAP),
            f64::from(SPLITS_EDITOR_COLUMN_WIDTH)
        );
    }

    for (_, bounds) in side {
        assert_eq!(bounds.width(), f64::from(SPLITS_EDITOR_COLUMN_WIDTH));
    }
}

fn gap_has_scrollbar(
    editor: &mut SplitsEditorWindow,
    fonts: &FontContext,
    size: (f32, f32),
    panel: Rect,
    bottom: f64,
    appearance: Appearance,
) -> bool {
    let mut surface = surfaces::raster_n32_premul((1, size.1.ceil() as i32)).unwrap();
    let canvas = surface.canvas();
    // Only the action viewport may paint here. Centering the strip in the gap
    // avoids rounded-edge antialiasing and does not pin color-rounding details.
    canvas.translate((-(panel.left - SPLITS_EDITOR_COLUMN_GAP * 0.5), 0.0));
    editor.shell.root.draw(canvas, fonts, false).unwrap();

    let info = ImageInfo::new(
        (1, size.1.ceil() as i32),
        ColorType::RGBA8888,
        AlphaType::Premul,
    );

    let mut pixels = vec![0; info.height() as usize * 4];
    assert!(canvas.read_pixels(&info, &mut pixels, 4, (0, 0)));
    let background = appearance.panel_background_color();
    let background = [
        background.r(),
        background.g(),
        background.b(),
        background.a(),
    ];
    let top = (panel.top as f64 - ACTION_TOP_PADDING).ceil().max(0.0) as usize;
    pixels[top * 4..bottom.floor() as usize * 4]
        .as_chunks::<4>()
        .0
        .iter()
        .any(|pixel| *pixel != background)
}

#[test]
fn localized_rows_align_and_minimum_fits_every_fixed_action_without_scrolling() {
    let fonts = FontContext::new(FontMgr::new());
    let minimum = (SPLITS_EDITOR_MIN_WIDTH, SPLITS_EDITOR_MIN_HEIGHT);
    let mut required_height = (0.0_f64, String::new());

    for &lang in SUPPORTED_LANGUAGES {
        for appearance in [Appearance::Dark, Appearance::Light] {
            for tab in [SplitsEditorTab::RealTime, SplitsEditorTab::Variables] {
                for size in [FORCED_SIZES[0], minimum, FORCED_SIZES[1]] {
                    let (mut editor, panel) = fixture(lang, appearance, tab);
                    let (update, _) = tree(&mut editor, &fonts, size).into_parts();
                    let panel = panel.get();
                    assert_alignment(&update, panel, lang);
                    let side = actions(&update, lang);

                    assert_eq!(
                        side.len(),
                        if tab == SplitsEditorTab::Variables {
                            1
                        } else {
                            9
                        }
                    );

                    let bottom = body_bottom(&update, lang);
                    let overflow = side.last().unwrap().1.y1 > bottom;

                    assert_eq!(
                        gap_has_scrollbar(&mut editor, &fonts, size, panel, bottom, appearance),
                        overflow
                    );

                    if size == minimum {
                        assert!(!overflow, "{} requires taller minimum", lang.name());

                        for (_, bounds) in &side {
                            assert!(bounds.y0 >= f64::from(panel.top), "action top is visible");
                            assert!(bounds.y1 <= bottom, "action bottom is visible");
                        }

                        let needed = f64::from(size.1) + side.last().unwrap().1.y1 - bottom;

                        if needed > required_height.0 {
                            required_height = (needed, lang.name().to_owned());
                        }
                    }
                }
            }
        }
    }

    eprintln!(
        "required localized client height: {} px ({})",
        required_height.0, required_height.1
    );

    assert!(required_height.0 <= f64::from(SPLITS_EDITOR_MIN_HEIGHT));
}

#[test]
fn forced_and_dynamic_overflow_keeps_alignment_and_reveals_every_focused_action() {
    let fonts = FontContext::new(FontMgr::new());

    for &lang in SUPPORTED_LANGUAGES {
        for appearance in [Appearance::Dark, Appearance::Light] {
            for tab in [
                SplitsEditorTab::RealTime,
                SplitsEditorTab::Variables,
                SplitsEditorTab::AutoSplitter,
            ] {
                let (mut editor, panel) = fixture(lang, appearance, tab);

                if tab == SplitsEditorTab::AutoSplitter {
                    let mut content = Column::new().spacing(8.0);

                    for _ in 0..MANY_ACTIONS {
                        content = content.push(side_button(
                            SplitsEditorCommand::AutoSplitter(
                                AutoSplitterCommand::AutoSplitterWebsite(
                                    "https://example.org/".into(),
                                ),
                            ),
                            &editor.language,
                            appearance,
                        ));
                    }

                    editor.auto_splitter.catalog.actions.set_child(content);

                    for size in [
                        FORCED_SIZES[0],
                        (SPLITS_EDITOR_MIN_WIDTH, SPLITS_EDITOR_MIN_HEIGHT),
                        FORCED_SIZES[1],
                    ] {
                        let (dynamic, _) = tree(&mut editor, &fonts, size).into_parts();
                        assert_alignment(&dynamic, panel.get(), lang);
                        assert_eq!(actions(&dynamic, lang).len(), MANY_ACTIONS);
                        assert!(gap_has_scrollbar(
                            &mut editor,
                            &fonts,
                            size,
                            panel.get(),
                            body_bottom(&dynamic, lang),
                            appearance
                        ));
                    }
                }

                // Leave enough vertical space for one entire button in every
                // locale, while forcing even the one-button Variables column
                // to overflow its thirty-pixel top alignment padding.
                let (roomy, _) = tree(
                    &mut editor,
                    &fonts,
                    (SPLITS_EDITOR_MIN_WIDTH, SPLITS_EDITOR_MIN_HEIGHT),
                )
                .into_parts();
                let tallest = actions(&roomy, lang)
                    .iter()
                    .map(|(_, bounds)| bounds.height())
                    .fold(0.0_f64, f64::max);
                let area_top = f64::from(panel.get().top) - ACTION_TOP_PADDING;

                let size = (
                    SPLITS_EDITOR_MIN_WIDTH,
                    (f64::from(SPLITS_EDITOR_MIN_HEIGHT) - (body_bottom(&roomy, lang) - area_top)
                        + tallest
                        + ACTION_TOP_PADDING * 0.5) as f32,
                );

                let (initial, paths) = tree(&mut editor, &fonts, size).into_parts();
                let side = actions(&initial, lang);
                assert_alignment(&initial, panel.get(), lang);
                let bottom = body_bottom(&initial, lang);
                assert!(gap_has_scrollbar(
                    &mut editor,
                    &fonts,
                    size,
                    panel.get(),
                    bottom,
                    appearance
                ));

                for &(id, _) in &side {
                    editor.shell.root.handle_accessibility_action(
                        &paths[&id],
                        &ActionRequest {
                            action: Action::Focus,
                            target_tree: TreeId::ROOT,
                            target_node: id,
                            data: None,
                        },
                    );

                    let (focused, _) = tree(&mut editor, &fonts, size).into_parts();
                    assert_alignment(&focused, panel.get(), lang);
                    let bounds = focused
                        .nodes
                        .iter()
                        .find(|(node, _)| *node == id)
                        .unwrap()
                        .1
                        .bounds()
                        .unwrap();

                    assert!(
                        bounds.y0 >= area_top && bounds.y1 <= bottom,
                        "{} focused action {bounds:?} outside {area_top}..{bottom}",
                        lang.name()
                    );
                }

                editor.shell.root.clear_focus();
                assert!(editor.shell.root.focus_first());
                let mut visited = Vec::new();

                for _ in 0..initial.nodes.len() {
                    let (focused, _) = tree(&mut editor, &fonts, size).into_parts();

                    if let Some((id, bounds)) = actions(&focused, lang)
                        .into_iter()
                        .find(|(id, _)| *id == focused.focus)
                    {
                        assert!(bounds.y0 >= area_top && bounds.y1 <= bottom);
                        visited.push(id);
                    }

                    if !editor.shell.root.advance_focus_within(false) {
                        break;
                    }
                }

                assert_eq!(visited, side.iter().map(|(id, _)| *id).collect::<Vec<_>>());
                editor.shell.root.clear_focus();
                editor.shell.root.handle_event(Event::PointerPosition {
                    position: Point::new(first_action_center_x(&side), area_top as f32 + 1.0),
                });

                for direction in [1.0, -1.0] {
                    editor.shell.root.handle_event(Event::MouseWheel {
                        delta: &MouseScrollDelta::PixelDelta(PhysicalPosition::new(
                            0.0,
                            direction * SCROLL_TO_END_PIXELS,
                        )),
                        phase: TouchPhase::Moved,
                        source: ScrollSource::Unknown,
                    });
                    let (scrolled, _) = tree(&mut editor, &fonts, size).into_parts();
                    assert_alignment(&scrolled, panel.get(), lang);
                    let scrolled = actions(&scrolled, lang);

                    if direction > 0.0 {
                        assert_eq!(
                            scrolled.first().unwrap().1.y0,
                            area_top + ACTION_TOP_PADDING
                        );
                    } else {
                        let last = scrolled.last().unwrap().1;
                        assert!(last.y0 >= area_top && last.y1 <= bottom);
                    }
                }
            }
        }
    }
}

fn first_action_center_x(side: &[(NodeId, AccesskitRect)]) -> f32 {
    let first = side.first().unwrap().1;
    ((first.x0 + first.x1) * 0.5) as f32
}

#[test]
fn menu_buttons_request_a_frame_after_accessible_activation_in_every_language() {
    let fonts = FontContext::new(FontMgr::new());

    for &lang in SUPPORTED_LANGUAGES {
        let mut editor = window_with_appearance(&LiveLanguage::new(lang), Appearance::Dark);

        for label in [
            Label::ComparisonsMenu,
            Label::CleaningMenu,
            Label::ChooseGameIconTitle,
            Label::SetSegmentIcon,
        ] {
            let (tree, paths) =
                tree(&mut editor, &fonts, (800.0, SPLITS_EDITOR_MIN_HEIGHT)).into_parts();
            let (id, node) = tree
                .nodes
                .iter()
                .find(|(_, node)| {
                    node.role() == Role::Button && node.label() == Some(resolve(label, lang))
                })
                .unwrap();

            assert_eq!(node.has_popup(), Some(HasPopup::Menu));
            assert!(
                node.supports_action(Action::Click)
                    && node.supports_action(Action::ShowContextMenu)
            );
            assert_eq!(node.is_expanded(), Some(false));
            assert!(node.supports_action(Action::Expand));
            assert!(node.supports_action(Action::Collapse));

            let update = editor.handle_accessibility_action(
                &paths[id],
                &ActionRequest {
                    action: Action::Expand,
                    target_tree: TreeId::ROOT,
                    target_node: *id,
                    data: None,
                },
            );

            assert!(update.message.is_none() && update.needs_redraw);
            let frame = editor.shell.root.frame_request();
            assert!(frame.deadline.is_some() && !frame.animation);
            editor.shell.root.clear_focus();
            assert!(editor.shell.root.frame_request().deadline.is_none());
        }
    }
}
