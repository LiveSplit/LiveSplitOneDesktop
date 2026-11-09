//! Run-editor commits through accessibility without pointer or blur events.
//!
//! Real retained fields and command routing keep visible drafts separate from
//! core state until an editor action commits them. CPU layout supplies the
//! accessibility paths; these tests own no native windows or desktop resources.

use crate::{
    localization::{Label, resolve},
    window_commands::SplitsEditorWindowCommand,
    windows::{WindowContent, WindowWidget, splits_editor_window::controller::tests::window},
};
use livesplit_core::Lang;
use livesplit_gui::{
    FontContext,
    accesskit::{Action, ActionData, ActionRequest, Role, TreeId},
    graphics::text::FontMgr,
};

#[test]
fn accessibility_ok_commits_all_segment_drafts_without_pointer_or_blur_events() {
    let mut editor = window();
    let (tree, paths) = editor
        .accessibility_tree("fixture", &FontContext::new(FontMgr::new()), 1000.0, 700.0)
        .expect("the real editor lays out without a native window")
        .into_parts();
    let edits = [("Start", "Segmenté日本語"), ("Subsplit A", "Second â")];

    for (original, replacement) in edits {
        let (id, _) = tree
            .nodes
            .iter()
            .find(|(_, node)| node.role() == Role::TextInput && node.value() == Some(original))
            .expect("the segment input is exposed to accessibility");

        editor.handle_accessibility_action(
            &paths[id],
            &ActionRequest {
                action: Action::SetValue,
                target_tree: TreeId::ROOT,
                target_node: *id,
                data: Some(ActionData::Value(replacement.into())),
            },
        );
    }

    // Accessibility may set an unfocused field and activate OK directly. It
    // must not need a fabricated click or focus change to retain those drafts.
    assert_eq!(editor.editor.run().segment(0).name(), edits[0].0);
    assert_eq!(editor.editor.run().segment(1).name(), edits[1].0);
    let (ok, _) = tree
        .nodes
        .iter()
        .find(|(_, node)| {
            node.role() == Role::Button && node.label() == Some(resolve(Label::Ok, Lang::English))
        })
        .expect("the editor exposes its localized OK action");

    let update = editor.handle_accessibility_action(
        &paths[ok],
        &ActionRequest {
            action: Action::Click,
            target_tree: TreeId::ROOT,
            target_node: *ok,
            data: None,
        },
    );

    let Some(SplitsEditorWindowCommand::Apply { run, .. }) = update.message else {
        panic!("OK must publish the edited run");
    };
    assert_eq!(run.segment(0).name(), edits[0].1);
    assert_eq!(run.segment(1).name(), edits[1].1);
    assert_eq!(run.segment(2).name(), "Subsplit B");
}
