//! Exercise the real image and font forms at their measured size. AccessKit
//! actions use the same dispatch path as a mounted panel. Fixtures supply
//! languages, fonts and row models without creating windows or opening files.

use crate::{
    localization::SUPPORTED_LANGUAGES,
    windows::{
        EditorControls,
        settings_table::{
            Appearance, Label, SettingsBackgroundImage, SettingsFont, SettingsLayoutBackground,
            font::FontBinding,
            layout_background::LayoutBackgroundBinding,
            rows::{
                colors::image_form,
                editor_popup::{BROWSE, Caption, EDITED},
                font::font_form,
            },
            tr,
        },
    },
};
use livesplit_gui::{
    FontContext, PopupClose, PopupCommandQueue, PopupPanel, PopupUpdate, PopupValue,
    accesskit::{Action, ActionData, ActionRequest, Node, NodeId, Role, TreeId, TreeUpdate},
    graphics::text::FontMgr,
    widgets::measure_button,
};

#[track_caller]
fn find<'a>(tree: &'a TreeUpdate, role: Role, label: &str) -> (NodeId, &'a Node) {
    tree.nodes
        .iter()
        .find(|(_, node)| node.role() == role && node.label() == Some(label))
        .map(|(id, node)| (*id, node))
        .expect("the panel exposes the named control")
}

#[track_caller]
fn activate(
    panel: &mut PopupPanel<Caption>,
    fonts: &FontContext,
    role: Role,
    label: &str,
    value: Option<&str>,
) -> PopupUpdate {
    let (tree, paths) = panel.tree_for_tests(fonts).unwrap().into_parts();
    let (id, _) = find(&tree, role, label);
    panel.action_for_tests(
        &paths[&id],
        &ActionRequest {
            action: if value.is_some() {
                Action::SetValue
            } else {
                Action::Click
            },
            data: value.map(|value| ActionData::Value(value.into())),
            target_node: id,
            target_tree: TreeId::ROOT,
        },
    )
}

#[test]
fn image_form_fits_both_captions_and_keeps_adjustments_when_browsing() {
    let fonts = FontContext::new(FontMgr::new());
    let controls = EditorControls::for_tests();
    for &lang in SUPPORTED_LANGUAGES {
        let model = LayoutBackgroundBinding::new(
            SettingsLayoutBackground::Image(SettingsBackgroundImage::default()),
            lang,
            Appearance::Light,
        );
        let fields = [model.brightness, model.opacity, model.blur];
        let open = || image_form(&model.image, &fields, Appearance::Light, lang, &controls);
        for caption in [Label::ChooseImage, Label::ChangeImage] {
            let mut panel = open();
            let (tree, _) = panel.tree_for_tests(&fonts).unwrap().into_parts();
            let label = tr(caption, lang);
            let button = find(&tree, Role::Button, label).1.bounds().unwrap();
            let intrinsic = measure_button(&fonts, &Appearance::Light.dialog_button_style(), label);
            assert!(button.width() >= f64::from(intrinsic.width));
            assert!(button.height() >= f64::from(intrinsic.height));
            let document = tree
                .nodes
                .iter()
                .find(|(_, n)| n.role() == Role::Document)
                .unwrap()
                .1
                .bounds()
                .unwrap();
            let mut bottom = button.y1;
            for (field, value) in [
                (Label::Brightness, "27"),
                (Label::Opacity, "52"),
                (Label::Blur, "8"),
            ] {
                let name = tr(field, lang);
                let (_, node) = find(&tree, Role::TextInput, name);
                let bounds = node.bounds().unwrap();
                assert!(
                    bounds.y0 >= bottom && bounds.y1 <= document.y1 && bounds.x1 <= document.x1
                );
                bottom = bounds.y1;
                let update = activate(&mut panel, &fonts, Role::TextInput, name, Some(value));
                assert_eq!(update.close, PopupClose::None);
                if matches!(caption, Label::ChooseImage) {
                    assert_eq!(update.result, Some(PopupValue::Custom(EDITED)));
                } else {
                    assert_eq!(node.value(), Some(value));
                    assert_eq!(update.result, None);
                }
            }
            let browse = activate(&mut panel, &fonts, Role::Button, label, None);
            assert_eq!(browse.close, PopupClose::Subtree);
            assert_eq!(browse.result, Some(PopupValue::Custom(BROWSE)));
            model.image.select_image_bytes(b"fixture.image".to_vec());
        }
    }
}

#[test]
fn font_form_edits_the_retained_selection_and_publishes_each_change_once() {
    let fonts = FontContext::new(FontMgr::new());
    let queue = PopupCommandQueue::new();
    for &lang in SUPPORTED_LANGUAGES {
        let model = FontBinding::new(
            Some(&SettingsFont::default()),
            ["fixture.family".into()],
            lang,
        );
        let open = || font_form(&model, Appearance::Dark, lang, &queue.producer());
        let mut panel = open();
        let fields = [
            (Label::FontFamilyPlaceholder, &model.family, 0),
            (Label::Style, &model.style, 1),
            (Label::Weight, &model.weight, 1),
            (Label::Stretch, &model.stretch, 1),
        ];
        for (label, handle, index) in fields {
            let selection = handle.items()[index].clone();
            let label = tr(label, lang);
            let update = activate(&mut panel, &fonts, Role::ComboBox, label, Some(&selection));
            assert_eq!(update.close, PopupClose::None);
            assert_eq!(update.result, Some(PopupValue::Custom(EDITED)));
            assert_eq!(handle.selected_index(), Some(index));
            assert_eq!(
                activate(&mut panel, &fonts, Role::ComboBox, label, Some(&selection)).result,
                None
            );
        }
        let (tree, _) = open().tree_for_tests(&fonts).unwrap().into_parts();
        for (label, handle, _) in fields {
            assert_eq!(
                find(&tree, Role::ComboBox, tr(label, lang)).1.value(),
                handle.selected_text().as_deref()
            );
        }
    }
}
