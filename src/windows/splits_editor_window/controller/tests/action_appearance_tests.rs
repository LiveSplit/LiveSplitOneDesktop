//! Action-rail snapshots, cache retention and command/enablement fidelity.
//!
//! The parent supplies real CPU editors. Paint and accessibility use shared local
//! fixtures; no command reaches the editor controller or opens a native popup.
//! Appearance publication must not replace cached controls or their focus.

use livesplit_gui::WindowPresentation;

use crate::{
    localization::LiveLanguage,
    windows::splits_editor_window::{
        SplitsEditorWindow,
        action::{SplitsEditorCommand, SplitsEditorSidePanelKind, SplitsEditorTab},
        comparisons::ComparisonsCommand,
        controller::tests::{
            shell_appearance_tests::{
                ButtonReference, assert_button_paint, assert_only_slot_paint_changed, paint,
                paint_slot, tree,
            },
            window_with_appearance, window_with_appearance_reader,
        },
        layout::SPLITS_EDITOR_SIDE_BUTTON_WIDTH,
        segments::SegmentCommand,
        variables::VariablesCommand,
    },
};
use livesplit_core::Lang;
use livesplit_gui::{
    FontContext,
    accesskit::{Action, ActionRequest, Role, TreeId},
    skia_safe::FontMgr,
    theme::{Appearance, FONT_SIZE_CONTROL, LiveAppearance},
    widgets::{ButtonData, Widget, WidgetSlot},
};

fn enable_actions(editor: &SplitsEditorWindow, enabled: bool) {
    for handle in [
        &editor.segments.action_buttons.remove,
        &editor.segments.action_buttons.create_group,
        &editor.segments.action_buttons.remove_group,
        &editor.segments.action_buttons.move_up,
        &editor.segments.action_buttons.move_down,
    ] {
        handle.set(enabled);
    }
}

fn assert_rail(
    editor: &mut SplitsEditorWindow,
    fonts: &FontContext,
    appearance: Appearance,
    enabled: bool,
) -> Vec<livesplit_gui::accesskit::Rect> {
    let pixels = paint(&mut editor.shell.root, fonts);
    let mut rail = WidgetSlot::new(editor.shell.action_panel.clone());
    let (tree, paths) = tree(&rail).into_parts();
    let expected =
        if editor.shell.active_tab.side_panel_kind() == SplitsEditorSidePanelKind::Variables {
            vec![(
                SplitsEditorCommand::Variables(VariablesCommand::OpenAddVariablePrompt),
                true,
            )]
        } else {
            vec![
                (
                    SplitsEditorCommand::Segments(SegmentCommand::InsertSegmentAbove),
                    true,
                ),
                (
                    SplitsEditorCommand::Segments(SegmentCommand::InsertSegmentBelow),
                    true,
                ),
                (
                    SplitsEditorCommand::Segments(SegmentCommand::RemoveSegments),
                    enabled,
                ),
                (
                    SplitsEditorCommand::Segments(SegmentCommand::MoveSegmentsUp),
                    enabled,
                ),
                (
                    SplitsEditorCommand::Segments(SegmentCommand::MoveSegmentsDown),
                    enabled,
                ),
                (
                    SplitsEditorCommand::Segments(SegmentCommand::CreateGroup),
                    enabled,
                ),
                (
                    SplitsEditorCommand::Segments(SegmentCommand::RemoveGroup),
                    enabled,
                ),
                (
                    SplitsEditorCommand::Comparisons(ComparisonsCommand::OpenComparisonsMenu),
                    true,
                ),
                (
                    SplitsEditorCommand::Comparisons(ComparisonsCommand::OpenCleaningMenu),
                    true,
                ),
            ]
        };
    let nodes: Vec<_> = tree
        .nodes
        .iter()
        .filter(|(_, node)| node.role() == Role::Button)
        .collect();
    assert_eq!(nodes.len(), expected.len());
    let mut geometry = Vec::new();
    for ((id, node), (command, enabled)) in nodes.into_iter().zip(expected) {
        let action = command.clone().with_language(&editor.language);
        assert_eq!(node.label(), Some(action.label()));
        let bounds = node.bounds().expect("action buttons expose their bounds");
        // Expected compact rail overrides, independent of the helper under test.
        const MIN_BUTTON_HEIGHT: f32 = 30.0;
        let mut style = appearance.button_style();
        style.font_size = FONT_SIZE_CONTROL;
        style.min_width = SPLITS_EDITOR_SIDE_BUTTON_WIDTH;
        style.min_height = MIN_BUTTON_HEIGHT;
        // Fallback fonts may need more than the minimum. The independent button
        // below checks the exact measured height for the current font manager.
        assert!(bounds.height() >= f64::from(MIN_BUTTON_HEIGHT));
        // These editors opened Dark: their outer body stays captured even when
        // the newly reconstructed buttons capture another palette.
        assert_button_paint(
            &pixels,
            bounds,
            action,
            Appearance::Dark,
            enabled,
            fonts,
            ButtonReference::Stretched(style),
        );
        geometry.push(bounds);
        if matches!(
            command,
            SplitsEditorCommand::Comparisons(ComparisonsCommand::OpenComparisonsMenu)
                | SplitsEditorCommand::Comparisons(ComparisonsCommand::OpenCleaningMenu)
        ) {
            // Opening requires a native Window. Preserve the wrapper protocol
            // without creating a deferred popup request in this CPU fixture.
            continue;
        }
        let update = rail.handle_accessibility_action(
            &paths[id],
            &ActionRequest {
                action: Action::Click,
                target_tree: TreeId::ROOT,
                target_node: *id,
                data: None,
            },
        );
        assert!(update.message.map(|action| action.command) == enabled.then_some(command));
    }
    geometry
}

#[test]
fn action_rails_capture_owner_at_replacement_and_retain_cached_focus_geometry_and_commands() {
    let fonts = FontContext::new(FontMgr::new());
    let language = LiveLanguage::new(Lang::Japanese);
    let mut owner = LiveAppearance::new(Appearance::Dark);
    let mut editor = window_with_appearance_reader(&language, owner.reader());
    let mut independent = window_with_appearance(&language, Appearance::Dark);
    let independent_pixels = paint(&mut independent.shell.root, &fonts);
    enable_actions(&editor, false);
    let geometry = assert_rail(&mut editor, &fonts, Appearance::Dark, false);
    enable_actions(&editor, true);
    assert_eq!(
        assert_rail(&mut editor, &fonts, Appearance::Dark, true),
        geometry
    );
    let mut rail = WidgetSlot::new(editor.shell.action_panel.clone());
    assert!(rail.focus_first());
    let captured = paint(&mut editor.shell.root, &fonts);
    let captured_table = paint_slot(&editor.shell.editor_panel, &fonts);
    let focused = tree(&rail).into_parts();
    owner.set(Appearance::Light);
    editor.sync_action_panel();
    assert!(rail.has_focus());
    assert_only_slot_paint_changed(
        &captured,
        &paint(&mut editor.shell.root, &fonts),
        &captured_table,
        &paint_slot(&editor.shell.editor_panel, &fonts),
    );
    editor.shell.active_tab = SplitsEditorTab::GameTime;
    editor.sync_action_panel();
    assert!(rail.has_focus());
    assert_eq!(tree(&rail).into_parts().0.focus, focused.0.focus);
    assert_only_slot_paint_changed(
        &captured,
        &paint(&mut editor.shell.root, &fonts),
        &captured_table,
        &paint_slot(&editor.shell.editor_panel, &fonts),
    );
    editor.theme_changed();
    enable_actions(&editor, false);
    assert_eq!(
        assert_rail(&mut editor, &fonts, Appearance::Light, false),
        geometry
    );
    enable_actions(&editor, true);
    assert_eq!(
        assert_rail(&mut editor, &fonts, Appearance::Light, true),
        geometry
    );
    assert!(paint(&mut independent.shell.root, &fonts) == independent_pixels);
    editor.shell.active_tab = SplitsEditorTab::Variables;
    editor.sync_action_panel();
    let variable_geometry = assert_rail(&mut editor, &fonts, Appearance::Light, true);
    let retained = paint(&mut editor.shell.root, &fonts);
    let retained_table = paint_slot(&editor.shell.editor_panel, &fonts);
    owner.set(Appearance::Dark);
    editor.sync_action_panel();
    assert_only_slot_paint_changed(
        &retained,
        &paint(&mut editor.shell.root, &fonts),
        &retained_table,
        &paint_slot(&editor.shell.editor_panel, &fonts),
    );
    editor.theme_changed();
    assert_eq!(
        assert_rail(&mut editor, &fonts, Appearance::Dark, true),
        variable_geometry
    );
    let restored = paint(&mut editor.shell.root, &fonts);
    drop(owner);
    editor.theme_changed();
    assert!(paint(&mut editor.shell.root, &fonts) == restored);
}
