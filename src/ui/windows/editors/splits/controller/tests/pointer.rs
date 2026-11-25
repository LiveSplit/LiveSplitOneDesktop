//! Mouse editing through the real splits-editor tree. A hidden window provides
//! the pointer event's native owner. Input and painting stay in this fixture.

use crate::{
    localization::{Label, LiveLanguage},
    ui::{
        editor_controls::EditorControls,
        windows::{
            WindowContent, WindowWidget,
            editors::splits::{
                SplitsEditorWindow,
                controller::tests::window_with_controls,
                segments::{
                    EditorRowTarget, SegmentIconMenuAction, selection::active_segment_index,
                },
            },
        },
    },
};
use livesplit_core::{Lang, Run, Segment, TimeSpan};
use livesplit_gui::{
    ClickSettings, FontContext, PopupCommandQueue, PopupResult, PopupValue, Window,
    WindowPresentation,
    accesskit::{Node, Rect, Role, TreeUpdate},
    graphics::{Point, surfaces, text::FontMgr},
    input::{ElementState, Ime, ModifiersState, MouseButton},
    run_with_hidden_window,
    text_input::EditCommand,
    theme::{Appearance, LiveAppearance},
    widgets::{Event, RenderState},
};

#[track_caller]
fn editor_for_segments(names: &[&str], popups: &PopupCommandQueue) -> SplitsEditorWindow {
    let mut run = Run::new();
    for &name in names {
        run.push_segment(Segment::new(name));
    }
    window_with_controls(
        run,
        &LiveLanguage::new(Lang::English),
        LiveAppearance::new(Appearance::Dark).reader(),
        EditorControls::new(popups.producer()),
    )
}

#[track_caller]
fn painted_tree(editor: &mut SplitsEditorWindow) -> TreeUpdate {
    let fonts = FontContext::new(FontMgr::new());
    let (width, height) = (1000, 700);
    let mut surface = surfaces::raster_n32_premul((width, height)).unwrap();
    editor
        .render(
            surface.canvas(),
            &fonts,
            width as f32,
            height as f32,
            RenderState {
                selection_active: true,
                caret_visible: true,
                pointer_position: None,
            },
        )
        .unwrap();
    editor
        .accessibility_tree("fixture", &fonts, width as f32, height as f32)
        .unwrap()
        .into_parts()
        .0
}

#[track_caller]
fn field_bounds(tree: &TreeUpdate, matches: impl Fn(&Node) -> bool) -> Rect {
    tree.nodes
        .iter()
        .find(|(_, node)| node.role() == Role::TextInput && matches(node))
        .unwrap()
        .1
        .bounds()
        .unwrap()
}

fn center(rect: Rect) -> Point {
    Point::new(
        (0.5 * (rect.x0 + rect.x1)) as f32,
        (0.5 * (rect.y0 + rect.y1)) as f32,
    )
}

fn mouse(
    owner: &Window,
    editor: &mut SplitsEditorWindow,
    state: ElementState,
    button: MouseButton,
    position: Point,
) {
    editor.handle_event(Event::MouseInput {
        state,
        button,
        position: Some(position),
        window: owner,
        click_settings: ClickSettings::SINGLE,
    });
}

fn click(owner: &Window, editor: &mut SplitsEditorWindow, position: Point) {
    for state in [ElementState::Pressed, ElementState::Released] {
        mouse(owner, editor, state, MouseButton::Left, position);
    }
}

fn replace_focused_text(editor: &mut SplitsEditorWindow, text: &str) {
    editor.handle_event(Event::Edit {
        command: EditCommand::SelectAll,
        repeat: false,
        kill_buffer: &Default::default(),
        viewport: None,
    });
    editor.handle_event(Event::Ime(Ime::Commit(text.into())));
}

#[test]
#[ignore = "uses a hidden native owner to dispatch clicks to an empty segment icon"]
fn both_buttons_open_the_empty_segment_icon_menu_for_its_row() {
    run_with_hidden_window(|owner| {
        let popups = PopupCommandQueue::new();
        let mut editor = editor_for_segments(&["First", "Second"], &popups);
        let tree = painted_tree(&mut editor);
        let icon = tree
            .nodes
            .iter()
            .filter(|(_, node)| {
                node.role() == Role::Button
                    && node.label() == Some(editor.resolve(Label::SetSegmentIcon))
            })
            .nth(1)
            .unwrap()
            .1
            .bounds()
            .unwrap();

        for button in [MouseButton::Left, MouseButton::Right] {
            for state in [ElementState::Pressed, ElementState::Released] {
                let update = editor.handle_event(Event::MouseInput {
                    state,
                    button,
                    position: Some(center(icon)),
                    window: owner,
                    click_settings: ClickSettings::SINGLE,
                });
                // The file chooser belongs to the menu's Set Icon command.
                assert!(update.message.is_none());
            }
            assert!(matches!(
                editor.segments.segment_icon_menu.action(&PopupResult::new(
                    editor
                        .segments
                        .segment_icon_menu
                        .source_for(EditorRowTarget::Segment(1)),
                    PopupValue::Menu(SegmentIconMenuAction::SetIcon.id()),
                )),
                Some((SegmentIconMenuAction::SetIcon, EditorRowTarget::Segment(1)))
            ));
        }
    })
    .unwrap();
}

#[test]
#[ignore = "requires a Windows desktop for the hidden pointer-event owner"]
fn dragging_across_rows_and_opening_a_text_menu_keep_edits_in_the_selected_row() {
    run_with_hidden_window(|owner| {
        let names = ["First", "Second", "Third"];
        // Keep the editor's text menu alive in memory for the entire gesture.
        let popups = PopupCommandQueue::new();
        let mut editor = editor_for_segments(&names, &popups);
        let tree = painted_tree(&mut editor);
        let [first, second, third] =
            names.map(|name| center(field_bounds(&tree, |node| node.value() == Some(name))));

        // The last hover can still be outside the table when the platform
        // reports a press over the second row without a preceding move.
        let outside = Point::new(-1.0, -1.0);
        editor.handle_event(Event::CursorMoved {
            position: outside,
            window: owner,
        });
        mouse(
            owner,
            &mut editor,
            ElementState::Pressed,
            MouseButton::Left,
            second,
        );
        assert_eq!(active_segment_index(&editor.editor_state()), 1);
        assert!(editor.shell.editor_panel.captures_pointer());
        editor.handle_event(Event::CursorMoved {
            position: third,
            window: owner,
        });
        assert_eq!(active_segment_index(&editor.editor_state()), 1);
        editor.handle_event(Event::CursorMoved {
            position: outside,
            window: owner,
        });
        mouse(
            owner,
            &mut editor,
            ElementState::Released,
            MouseButton::Left,
            outside,
        );
        assert!(!editor.shell.editor_panel.captures_pointer());
        assert_eq!(active_segment_index(&editor.editor_state()), 1);
        replace_focused_text(&mut editor, "Edited after drag");

        // The text menu can acquire a new caret without an intervening left
        // press. Keyboard input and the selection must move together there.
        mouse(
            owner,
            &mut editor,
            ElementState::Pressed,
            MouseButton::Right,
            first,
        );
        mouse(
            owner,
            &mut editor,
            ElementState::Released,
            MouseButton::Right,
            first,
        );
        assert_eq!(active_segment_index(&editor.editor_state()), 0);
        assert_eq!(editor.run().segment(1).name(), "Edited after drag");
        replace_focused_text(&mut editor, "Edited after context menu");
        editor.commit_tab_inputs();
        assert_eq!(editor.run().segment(0).name(), "Edited after context menu");
        assert_eq!(editor.run().segment(1).name(), "Edited after drag");
        assert_eq!(editor.run().segment(2).name(), names[2]);
    })
    .unwrap();
}

#[test]
#[ignore = "requires a Windows desktop for the hidden pointer-event owner"]
fn clicking_and_shift_clicking_inside_a_split_leave_its_draft_live() {
    const DRAFT: &str = "0012.500";
    run_with_hidden_window(|owner| {
        let popups = PopupCommandQueue::new();
        let mut editor = editor_for_segments(&["First", "Second"], &popups);
        let tree = painted_tree(&mut editor);
        let bounds = field_bounds(&tree, |node| {
            node.label() == Some(editor.resolve(Label::SplitTime))
        });
        let second = center(field_bounds(&tree, |node| node.value() == Some("Second")));
        let split = editor.segments.segment_rows[0].split_time.clone();
        click(owner, &mut editor, center(bounds));
        replace_focused_text(&mut editor, DRAFT);
        // Shape the new text before clicking it, just as the runner paints a
        // frame after typing. Clicking before the first glyph places the caret
        // at the beginning, even in this right-aligned field.
        painted_tree(&mut editor);
        let y = center(bounds).y;
        click(owner, &mut editor, Point::new(bounds.x0 as f32 + 2.0, y));
        assert_eq!(split.text(), DRAFT);
        assert_eq!(
            editor.run().segment(0).personal_best_split_time().real_time,
            None
        );
        assert!(
            editor.segments.segment_rows[0]
                .segment_time
                .text()
                .is_empty()
        );

        editor.handle_event(Event::ModifiersChanged(ModifiersState::SHIFT));
        click(owner, &mut editor, Point::new(bounds.x1 as f32 - 2.0, y));
        editor.handle_event(Event::ModifiersChanged(ModifiersState::empty()));
        split.with_field_mut(|field| {
            assert_eq!(field.input.selected_text().as_deref(), Some(DRAFT))
        });
        assert_eq!(
            editor.run().segment(0).personal_best_split_time().real_time,
            None
        );

        // Moving to another row must submit the old row before changing the
        // active segment, including its derived duration.
        click(owner, &mut editor, second);
        let expected = TimeSpan::from_seconds(12.5);
        assert_eq!(active_segment_index(&editor.editor_state()), 1);
        assert_eq!(
            editor.run().segment(0).personal_best_split_time().real_time,
            Some(expected)
        );
        assert_eq!(
            editor.run().segment(1).personal_best_split_time().real_time,
            None
        );
        assert_eq!(
            TimeSpan::parse(
                &editor.segments.segment_rows[0].segment_time.text(),
                Lang::English
            )
            .unwrap(),
            expected
        );
    })
    .unwrap();
}
