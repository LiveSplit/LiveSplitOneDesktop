//! Mouse editing through the real splits-editor tree. A hidden window provides
//! the pointer event's native owner. Input and painting stay in this fixture.

use crate::{
    localization::LiveLanguage,
    windows::{
        EditorControls, WindowContent, WindowWidget,
        splits_editor_window::{
            SplitsEditorWindow, controller::tests::window_with_controls, util::active_segment_index,
        },
    },
};
use livesplit_core::{Lang, Run, Segment};
use livesplit_gui::{
    ClickSettings, FontContext, PopupCommandQueue, WindowPresentation,
    accesskit::Role,
    graphics::{Point, surfaces, text::FontMgr},
    input::{ElementState, Ime, MouseButton},
    run_with_hidden_window,
    text_input::EditCommand,
    theme::{Appearance, LiveAppearance},
    widgets::{Event, RenderState},
};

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
#[ignore = "requires a Windows desktop for the hidden pointer-event owner"]
fn dragging_across_rows_and_opening_a_text_menu_keep_edits_in_the_selected_row() {
    run_with_hidden_window(|owner| {
        let names = ["First", "Second", "Third"];
        let mut run = Run::new();
        for name in names {
            run.push_segment(Segment::new(name));
        }
        // Accept the editor's real context-menu request without presenting a
        // popup on the desktop. The queue lives until the gesture is complete.
        let popups = PopupCommandQueue::new();
        let mut editor = window_with_controls(
            run,
            &LiveLanguage::new(Lang::English),
            LiveAppearance::new(Appearance::Dark).reader(),
            EditorControls::new(popups.producer()),
        );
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
        let (tree, _) = editor
            .accessibility_tree("fixture", &fonts, width as f32, height as f32)
            .unwrap()
            .into_parts();
        let [first, second, third] = names.map(|name| {
            let bounds = tree
                .nodes
                .iter()
                .find(|(_, node)| node.role() == Role::TextInput && node.value() == Some(name))
                .unwrap()
                .1
                .bounds()
                .unwrap();
            Point::new(
                (0.5 * (bounds.x0 + bounds.x1)) as f32,
                (0.5 * (bounds.y0 + bounds.y1)) as f32,
            )
        });
        let mouse = |editor: &mut SplitsEditorWindow, state, button, position| {
            editor.handle_event(Event::MouseInput {
                state,
                button,
                position: Some(position),
                window: owner,
                click_settings: ClickSettings::SINGLE,
            });
        };

        // The last hover can still be outside the table when the platform
        // reports a press over the second row without a preceding move.
        let outside = Point::new(-1.0, -1.0);
        editor.handle_event(Event::CursorMoved {
            position: outside,
            window: owner,
        });
        mouse(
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
            &mut editor,
            ElementState::Pressed,
            MouseButton::Right,
            first,
        );
        mouse(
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
