//! Two-column form semantics, stable IDs and action routing across row-group
//! updates. The fixture uses the same portable widgets as the settings editor.

use crate::{
    AccessibilityBuilder, FontContext,
    graphics::{Rect, text::FontMgr},
    theme::Appearance,
    widgets::{Table, TextBlock, Toggle, ToggleHandle, Widget},
};
use accesskit::{Action, ActionRequest, Node, NodeId, Role, TreeId, TreeUpdate};

#[track_caller]
fn child(tree: &TreeUpdate, id: NodeId) -> &Node {
    &tree
        .nodes
        .iter()
        .find(|(candidate, _)| *candidate == id)
        .unwrap()
        .1
}

#[test]
fn inserting_an_earlier_group_row_preserves_field_identity_and_routing() {
    let appearance = Appearance::Light;
    let fonts = FontContext::new(FontMgr::new());
    let bounds = Rect::from_wh(480.0, 280.0);
    let retained = ToggleHandle::new(false);
    let mut stable = None;
    for inserted in [false, true] {
        let mut table: Table<()> = Table::with_style(appearance.table_style());
        if inserted {
            table = table.push_row(
                TextBlock::label("earlier", appearance.body_text_style()),
                Toggle::new_with_style("", ToggleHandle::new(false), appearance.toggle_style()),
            );
        }
        table = table.start_row_group().push_row(
            TextBlock::label("retained", appearance.body_text_style()),
            Toggle::new_with_style("", retained.clone(), appearance.toggle_style()),
        );
        table.layout(&fonts, bounds).unwrap();
        let mut builder = AccessibilityBuilder::new("fixture", bounds);
        let mut roots = Vec::new();
        table.append_accessibility(&mut builder, &mut Vec::new(), &mut roots);
        let [table_id] = roots[..] else {
            panic!("one form table")
        };
        let (tree, paths) = builder.finish(roots).into_parts();
        let table_node = child(&tree, table_id);
        let index = usize::from(inserted);
        assert_eq!(table_node.role(), Role::Table);
        assert_eq!(table_node.column_count(), Some(2));
        assert_eq!(table_node.row_count(), Some(index + 1));
        let row_id = table_node.children()[index];
        let row = child(&tree, row_id);
        assert_eq!(row.role(), Role::Row);
        assert_eq!(row.row_index(), Some(index));
        let [header_id, cell_id] = row.children()[..] else {
            panic!("two cells")
        };
        let header = child(&tree, header_id);
        let cell = child(&tree, cell_id);
        assert_eq!((header.role(), cell.role()), (Role::RowHeader, Role::Cell));
        assert_eq!(
            (header.column_index(), cell.column_index()),
            (Some(0), Some(1))
        );
        assert_eq!(header.bounds().unwrap().x1, cell.bounds().unwrap().x0);
        let caption = header.children()[0];
        assert_eq!(child(&tree, caption).value(), Some("retained"));
        assert_eq!(header.labelled_by(), &[caption]);
        let toggle = cell.children()[0];
        assert_eq!(child(&tree, toggle).labelled_by(), &[caption]);

        let ids = [row_id, header_id, cell_id, caption, toggle];
        if let Some(previous) = stable {
            assert_eq!(ids, previous);
        }
        stable = Some(ids);
        let request = ActionRequest {
            action: Action::Click,
            target_node: toggle,
            target_tree: TreeId::ROOT,
            data: None,
        };
        table.handle_accessibility_action(&paths[&toggle], &request);
        assert_ne!(retained.get(), inserted);
    }
}

#[test]
fn layout_only_columns_keep_their_independent_controls() {
    let appearance = Appearance::Light;
    let fonts = FontContext::new(FontMgr::new());
    let bounds = Rect::from_wh(480.0, 280.0);
    let control =
        |label| Toggle::new_with_style(label, ToggleHandle::new(false), appearance.toggle_style());
    let mut table: Table<()> = Table::with_style(appearance.table_style())
        .for_layout_only()
        .push_row(control("left"), control("right"));
    table.layout(&fonts, bounds).unwrap();
    let mut builder = AccessibilityBuilder::new("fixture", bounds);
    let mut roots = Vec::new();
    table.append_accessibility(&mut builder, &mut Vec::new(), &mut roots);
    let [left, right] = roots[..] else {
        panic!("each column exposes its own control")
    };
    let (tree, _) = builder.finish(roots).into_parts();
    for (id, label) in [(left, "left"), (right, "right")] {
        let node = child(&tree, id);
        assert_eq!(node.role(), Role::Switch);
        assert_eq!(node.label(), Some(label));
        assert!(node.labelled_by().is_empty());
    }
}
