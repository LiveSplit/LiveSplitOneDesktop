//! Exercise the real image and font forms at their measured size. AccessKit
//! actions use the same dispatch path as a mounted panel. Fixtures supply
//! languages, fonts and row models without creating windows or opening files.

use crate::{
    layout_fonts,
    localization::SUPPORTED_LANGUAGES,
    windows::settings_table::{
        Appearance, Label, SettingsBackgroundImage, SettingsFont, SettingsLayoutBackground,
        appearance_tests::paint,
        font::FontBinding,
        layout_background::LayoutBackgroundBinding,
        rows::{
            colors::image_form,
            editor_popup::{BROWSE, Caption, EDITED},
            font::font_form,
            font_preview::FontPreview,
        },
        tr,
    },
};
use livesplit_gui::{
    FontContext, PopupClose, PopupCommandQueue, PopupPanel, PopupUpdate, PopupValue,
    accesskit::{Action, ActionData, ActionRequest, Node, NodeId, Role, TreeId, TreeUpdate},
    graphics::{Rect, text::FontMgr},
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
    value: Option<ActionData>,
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
            data: value,
            target_node: id,
            target_tree: TreeId::ROOT,
        },
    )
}

#[test]
fn image_form_fits_both_captions_and_keeps_adjustments_when_browsing() {
    let fonts = FontContext::new(FontMgr::new());
    for &lang in SUPPORTED_LANGUAGES {
        let model = LayoutBackgroundBinding::new(
            SettingsLayoutBackground::Image(SettingsBackgroundImage::default()),
            lang,
        );
        let fields = model.percentages;
        let open = || image_form(&model.image, &fields, Appearance::Light, lang);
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
            let mut column = None;
            for (field, value) in [
                (Label::Brightness, 27.0),
                (Label::Opacity, 52.0),
                (Label::Blur, 8.0),
            ] {
                let name = tr(field, lang);
                let (_, node) = find(&tree, Role::Slider, name);
                let bounds = node.bounds().unwrap();
                assert!(
                    bounds.y0 >= bottom && bounds.y1 <= document.y1 && bounds.x1 <= document.x1
                );
                assert_eq!(
                    *column.get_or_insert((bounds.x0, bounds.x1)),
                    (bounds.x0, bounds.x1)
                );
                bottom = bounds.y1;
                let update = activate(
                    &mut panel,
                    &fonts,
                    Role::Slider,
                    name,
                    Some(ActionData::NumericValue(value)),
                );
                assert_eq!(update.close, PopupClose::None);
                if matches!(caption, Label::ChooseImage) {
                    assert_eq!(update.result, Some(PopupValue::Custom(EDITED)));
                } else {
                    assert_eq!(node.numeric_value(), Some(value));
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
            let update = activate(
                &mut panel,
                &fonts,
                Role::ComboBox,
                label,
                Some(ActionData::Value(selection.as_str().into())),
            );
            assert_eq!(update.close, PopupClose::None);
            assert_eq!(update.result, Some(PopupValue::Custom(EDITED)));
            assert_eq!(handle.selected_index(), Some(index));
            assert_eq!(
                activate(
                    &mut panel,
                    &fonts,
                    Role::ComboBox,
                    label,
                    Some(ActionData::Value(selection.as_str().into()))
                )
                .result,
                None
            );
        }
        let (tree, _) = open().tree_for_tests(&fonts).unwrap().into_parts();
        let preview = find(&tree, Role::Label, tr(Label::FontPreview, lang)).1;
        assert!(
            preview
                .value()
                .unwrap()
                .contains(tr(Label::BestSegment, lang))
        );
        let mut column = None;
        for (label, handle, _) in fields {
            let bounds = find(&tree, Role::ComboBox, tr(label, lang))
                .1
                .bounds()
                .unwrap();
            assert!(bounds.y0 >= preview.bounds().unwrap().y1);
            assert_eq!(
                *column.get_or_insert((bounds.x0, bounds.x1)),
                (bounds.x0, bounds.x1)
            );
            assert_eq!(
                find(&tree, Role::ComboBox, tr(label, lang)).1.value(),
                handle.selected_text().as_deref()
            );
        }
    }
}

#[test]
fn font_preview_renders_the_selected_face_and_restores_the_original_sample() {
    use livesplit_core::Lang;

    let fonts = FontContext::new(FontMgr::new());
    let model = FontBinding::new(None, layout_fonts::families(&fonts), Lang::German);
    let select = |family| {
        let index = model
            .family
            .items()
            .iter()
            .position(|name| name == family)
            .expect("the chooser includes both bundled families");
        model.family.set_selected(Some(index));
    };
    let mut preview = FontPreview::new(model.clone(), Appearance::Light, Lang::German);
    let bounds = Rect::from_xywh(0.0, 0.0, 350.0, 76.0);
    select("Fira Sans");
    let first = paint(&mut preview, &fonts, bounds);
    assert!(first.as_chunks::<4>().0.iter().any(|pixel| pixel[3] != 0));
    select("LiveSplit Timer");
    assert!(paint(&mut preview, &fonts, bounds) != first);
    select("Fira Sans");
    assert!(paint(&mut preview, &fonts, bounds) == first);
}
