//! Windowless file selection through both auto-splitter forms. Use real
//! layout, focus and runtime settings; no native chooser or drag is started.

use crate::{
    app::{
        LiveSplitOne,
        tests::{
            auto_splitter::{install_fixture, open_editor, window_tree},
            support,
        },
    },
    localization::Label,
    ui::{
        commands::{AuxiliaryWindow, MainWindowCommand},
        windows::{AUTO_SPLITTER_WINDOW_KEY, SPLITS_EDITOR_WINDOW_KEY},
    },
};
use livesplit_core::{
    Lang,
    auto_splitting::{settings::Value, wasi_path},
};
use livesplit_gui::{
    FileDrop, FontContext, WindowKey,
    accesskit::{Action, ActionRequest, Node, NodeId, Role, TreeId, TreeUpdate},
    dispatch_accessibility_action,
    graphics::{Point, text::FontMgr},
    widgets::Event,
};
use std::{cell::Cell, fs, path::Path};

// Register two file settings and a plain text input once. Only Second
// suggests *.json, so the same fixture covers an unfiltered picker and a
// picker whose initial filter is narrower than its All Files override.
const FILE_SETTINGS: &[u8] = b"\0asm\x01\0\0\0\x01\x14\x03\x60\x04\x7f\x7f\x7f\x7f\0\
    \x60\x06\x7f\x7f\x7f\x7f\x7f\x7f\0\x60\0\0\
    \x02\x78\x03\x03env\x1duser_settings_add_file_select\0\0\
    \x03env\x29user_settings_add_file_select_name_filter\0\x01\
    \x03env\x1cuser_settings_add_text_input\0\x01\
    \x03\x02\x01\x02\x05\x03\x01\0\x01\x06\x06\x01\x7f\x01A\0\x0b\
    \x07\x13\x02\x06memory\x02\0\x06update\0\x03\
    \x0a\x3e\x01\x3c\0#\0\x04@\x0f\x0bA\x01$\0\
    A\0A\x05A\0A\x05\x10\0A\x05A\x06A\x05A\x06\x10\0\
    A\x05A\x06A\0A\0A\x0bA\x06\x10\x01\
    A\x11A\x04A\x11A\x04A\0A\0\x10\x02\x0b\
    \x0b\x1b\x01\0A\0\x0b\x15FirstSecond*.jsonText";

#[track_caller]
fn field<'a>(tree: &'a TreeUpdate, caption: &str) -> &'a (NodeId, Node) {
    let label = tree
        .nodes
        .iter()
        .find(|(_, node)| node.role() == Role::Label && node.value() == Some(caption))
        .unwrap()
        .0;
    tree.nodes
        .iter()
        .find(|(_, node)| node.role() == Role::TextInput && node.labelled_by() == [label])
        .unwrap()
}

#[track_caller]
fn offer(
    app: &mut LiveSplitOne,
    key: WindowKey,
    field: &Node,
    path: &Path,
    released: bool,
) -> bool {
    let bounds = field.bounds().unwrap();
    let point = Point::new(
        (bounds.x0 + bounds.width() / 2.0) as f32,
        (bounds.y0 + bounds.height() / 2.0) as f32,
    );
    let target = Cell::new(None);
    let event = Event::FileDrop(FileDrop::new(point, path, released, &target));
    let update = app.windows.get_mut(key).unwrap().dispatch_event(event);
    assert!(update.message.is_none(), "a drop must not open the chooser");

    if let Some(rect) = target.get() {
        assert!(rect.contains(point));
        assert_eq!(rect.width(), bounds.width() as f32);
        assert_eq!(rect.height(), bounds.height() as f32);
    }

    target.get().is_some()
}

#[test]
fn file_drops_apply_only_the_pointed_setting_in_both_editors() {
    let fonts = FontContext::new(FontMgr::new());
    let mut app = support::application(Lang::German);
    let files = install_fixture(&mut app, FILE_SETTINGS);
    let runtime = app.windows.main().unwrap().auto_splitting_runtime();
    let first = files.path().join("extensionless");
    let second = files.path().join("設定 file.dat");
    let folder = files.path().join("folder.json");
    let missing = files.path().join("gone.json");
    fs::write(&first, []).unwrap();
    fs::write(&second, []).unwrap();
    fs::create_dir(&folder).unwrap();

    for key in [AUTO_SPLITTER_WINDOW_KEY, SPLITS_EDITOR_WINDOW_KEY] {
        if key == SPLITS_EDITOR_WINDOW_KEY {
            open_editor(&mut app, &fonts);
        } else {
            app.handle_main_window_command(MainWindowCommand::OpenWindow(
                AuxiliaryWindow::AutoSplitter,
            ));
        }

        let (tree, paths) = window_tree(&mut app, &fonts, key).into_parts();
        let (id, input) = field(&tree, "First");
        assert!(offer(&mut app, key, input, &first, true));
        assert!(dispatch_accessibility_action(
            &mut app,
            key,
            &paths[id],
            &ActionRequest {
                action: Action::Focus,
                target_tree: TreeId::ROOT,
                target_node: *id,
                data: None,
            },
        ));

        let (tree, _) = window_tree(&mut app, &fonts, key).into_parts();
        assert_eq!(tree.focus, field(&tree, "First").0);
        let input = &field(&tree, "Second").1;
        let before = runtime.settings_map().unwrap();
        assert!(offer(&mut app, key, input, &second, false));
        assert!(runtime.settings_map().unwrap().is_unchanged(&before));
        assert!(offer(&mut app, key, input, &second, true));

        let selected = runtime.settings_map().unwrap();
        for (name, path) in [("First", &first), ("Second", &second)] {
            assert_eq!(
                selected.get(name),
                Some(&Value::String(wasi_path::from_native(path).unwrap().into()))
            );
        }

        // A refresh may have rebuilt the panel. Prove the current field is
        // hittable before treating an unclaimed drop as a rejected path.
        let (tree, _) = window_tree(&mut app, &fonts, key).into_parts();
        let input = &field(&tree, "Second").1;
        assert!(offer(&mut app, key, input, &second, false));

        // Even a matching suffix cannot turn a directory or a vanished
        // file into a valid selection. Ordinary text fields never claim files.
        assert!(!offer(&mut app, key, input, &folder, true));
        assert!(!offer(&mut app, key, input, &missing, true));
        assert!(!offer(&mut app, key, &field(&tree, "Text").1, &first, true));
        assert!(runtime.settings_map().unwrap().is_unchanged(&selected));

        let (tree, _) = window_tree(&mut app, &fonts, key).into_parts();
        assert_eq!(tree.focus, field(&tree, "First").0);
        let displayed = field(&tree, "Second").1.value().unwrap();
        assert_eq!(Path::new(displayed).file_name(), second.file_name());

        support::activate(&mut app, &fonts, key, Label::Cancel);
        assert!(runtime.settings_map().unwrap().is_empty());
    }
}
