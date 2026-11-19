//! Exercise the real image and font forms at their measured size. AccessKit
//! actions use the same dispatch path as a mounted panel. Fixtures supply
//! languages, fonts and row models without creating windows or opening files.

use crate::{
    layout_fonts,
    localization::{SUPPORTED_LANGUAGES, text_input_context_menu_labels},
    windows::settings_table::{
        Appearance, Label, SettingsBackgroundImage, SettingsFont, SettingsImage,
        SettingsLayoutBackground,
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
use livesplit_core::Lang;
use livesplit_gui::{
    FontContext, PopupClose, PopupCommandQueue, PopupPanel, PopupUpdate, PopupValue,
    accesskit::{Action, ActionData, ActionRequest, Node, NodeId, Role, TreeId, TreeUpdate},
    graphics::{AlphaType, ColorType, ImageInfo, Rect, surfaces, text::FontMgr},
    text_input::TextInputContextMenuLabelsHandle,
    theme::Contrast,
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
        let open = || image_form(&model.image, None, &fields, Appearance::Light, lang);
        for caption in [Label::ChooseImage, Label::ChangeImage] {
            let mut panel = open();
            let (tree, _) = panel.tree_for_tests(&fonts).unwrap().into_parts();
            let label = tr(caption, lang);
            let button = find(&tree, Role::Button, label).1.bounds().unwrap();
            assert_eq!(
                tree.nodes.iter().any(|(_, node)| node.label() == Some(tr(Label::ImagePreviewUnavailable, lang))),
                matches!(caption, Label::ChangeImage)
            );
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

/// Render the actual panel, then read a pixel relative to the image's
/// accessible bounds. Sampling the middle scanline avoids antialiased edges.
#[track_caller]
fn image_pixel(
    panel: &mut PopupPanel<Caption>,
    fonts: &FontContext,
    lang: Lang,
    x: f64,
) -> [u8; 4] {
    let (tree, _) = panel.tree_for_tests(fonts).unwrap().into_parts();
    let rect = find(&tree, Role::Image, tr(Label::ImagePreview, lang))
        .1
        .bounds()
        .unwrap();
    let size = tree
        .nodes
        .iter()
        .find(|(_, n)| n.role() == Role::Document)
        .unwrap()
        .1
        .bounds()
        .unwrap();
    let mut surface =
        surfaces::raster_n32_premul((size.width().ceil() as i32, size.height().ceil() as i32))
            .unwrap();
    let labels = TextInputContextMenuLabelsHandle::new(text_input_context_menu_labels(lang));
    panel
        .paint_for_tests(surface.canvas(), fonts, Appearance::Dark, false, &labels)
        .unwrap();
    let mut pixel = [0; 4];
    assert!(surface.canvas().read_pixels(
        &ImageInfo::new((1, 1), ColorType::RGBA8888, AlphaType::Premul),
        &mut pixel,
        4,
        (
            (rect.x0 + rect.width() * x) as i32,
            (rect.y0 + rect.height() * 0.5) as i32
        )
    ));
    pixel
}

#[test]
fn saved_and_replacement_images_preview_live_brightness_opacity_and_blur() {
    use crate::windows::settings_table::ImageSelectButtonHandle;
    use livesplit_gui::widgets::PercentageHandle;

    let fonts = FontContext::new(FontMgr::new());
    let lang = Lang::German;
    // A portable pixmap keeps the two halves and their sharp seam explicit.
    let header = b"P6\n32 16\n255\n";
    let mut bytes = header.to_vec();
    for _ in 0..16 {
        for x in 0..32 {
            bytes.extend(if x < 16 { [255, 0, 0] } else { [0, 0, 255] });
        }
    }
    let saved = SettingsImage::new(bytes.into(), SettingsImage::LARGE);
    let handle = ImageSelectButtonHandle::new(*saved.id());
    let fields = [1.0, 1.0, 0.0].map(PercentageHandle::new);
    let open = || image_form(&handle, Some(&saved), &fields, Appearance::Dark, lang);
    let mut panel = open();
    let adjust = |panel: &mut PopupPanel<Caption>, label, percent| {
        let edit = activate(
            panel,
            &fonts,
            Role::Slider,
            tr(label, lang),
            Some(ActionData::NumericValue(percent)),
        );
        assert_eq!(edit.result, Some(PopupValue::Custom(EDITED)));
    };
    assert_eq!(
        image_pixel(&mut panel, &fonts, lang, 0.25),
        [255, 0, 0, 255]
    );
    assert_eq!(
        image_pixel(&mut panel, &fonts, lang, 0.75),
        [0, 0, 255, 255]
    );
    adjust(&mut panel, Label::Brightness, 50.0);
    let dim = image_pixel(&mut panel, &fonts, lang, 0.25);
    assert!(
        (125..=130).contains(&dim[0]) && dim[1..] == [0, 0, 255],
        "{dim:?}"
    );
    adjust(&mut panel, Label::Opacity, 0.0);
    let checks = image_pixel(&mut panel, &fonts, lang, 0.25);
    adjust(&mut panel, Label::Brightness, 100.0);
    assert_eq!(image_pixel(&mut panel, &fonts, lang, 0.25), checks);
    adjust(&mut panel, Label::Opacity, 50.0);
    let blend = image_pixel(&mut panel, &fonts, lang, 0.25);
    for (channel, source) in [255_u8, 0, 0].into_iter().enumerate() {
        let expected = checks[channel].midpoint(source);
        assert!(
            blend[channel].abs_diff(expected) <= 2,
            "{blend:?} over {checks:?}"
        );
    }
    adjust(&mut panel, Label::Brightness, 0.0);
    let dark = image_pixel(&mut panel, &fonts, lang, 0.25);
    for channel in 0..3 {
        assert!(
            dark[channel].abs_diff(checks[channel] / 2) <= 2,
            "{dark:?} over {checks:?}"
        );
    }
    adjust(&mut panel, Label::Brightness, 100.0);
    adjust(&mut panel, Label::Opacity, 100.0);
    let sharp = image_pixel(&mut panel, &fonts, lang, 0.46);
    adjust(&mut panel, Label::Blur, 100.0);
    let soft = image_pixel(&mut panel, &fonts, lang, 0.46);
    assert!(
        soft[0] < sharp[0] && soft[2] > sharp[2],
        "{soft:?}, {sharp:?}"
    );
    assert_eq!(image_pixel(&mut open(), &fonts, lang, 0.46), soft);
    let mut replacement = header.to_vec();
    replacement.extend([0, 255, 0].repeat(32 * 16));
    assert!(handle.select_image_bytes(replacement));
    assert_eq!(
        image_pixel(&mut open(), &fonts, lang, 0.5),
        [0, 255, 0, 255]
    );
}

#[track_caller]
fn select_font_variant(
    panel: &mut PopupPanel<Caption>,
    fonts: &FontContext,
    lang: Lang,
    field: Label,
    variant: Label,
) -> Option<String> {
    let name = tr(field, lang);
    let update = activate(
        panel,
        fonts,
        Role::ComboBox,
        name,
        Some(ActionData::Value(tr(variant, lang).into())),
    );
    assert_eq!(update.result, Some(PopupValue::Custom(EDITED)));
    let (tree, _) = panel.tree_for_tests(fonts).unwrap().into_parts();
    let node = find(&tree, Role::ComboBox, name).1;
    assert!(!node.is_disabled());
    node.description().map(str::to_owned)
}

#[test]
fn font_chooser_hints_match_the_rendered_variants_and_keep_them_selectable() {
    let fonts = FontContext::new(FontMgr::new());
    let lang = Lang::German;
    let queue = PopupCommandQueue::new();
    let model = FontBinding::new(
        Some(&SettingsFont {
            family: layout_fonts::TEXT_FAMILY.into(),
            ..SettingsFont::default()
        }),
        [
            layout_fonts::TEXT_FAMILY.to_owned(),
            "fixture.missing.family".into(),
        ],
        lang,
    );
    let mut panel = font_form(
        &model,
        Appearance::Dark,
        lang,
        &queue.producer(),
        Some(&fonts),
    );
    // The bundled family has just one regular face. Every visible change
    // here comes from the active backend's matching and synthesis.
    let mut preview = FontPreview::new(model.clone(), Appearance::Dark, lang);
    let bounds = Rect::from_xywh(0.0, 0.0, 350.0, 76.0);
    let regular = paint(&mut preview, &fonts, bounds);
    let unavailable = Some(tr(Label::FontVariantUnavailable, lang));
    let hint = select_font_variant(&mut panel, &fonts, lang, Label::Weight, Label::Bold);
    let bold = paint(&mut preview, &fonts, bounds);
    assert!(bold != regular);
    assert!(hint.is_none());
    for weight in [
        Label::SemiBold,
        Label::ExtraBold,
        Label::Black,
        Label::ExtraBlack,
    ] {
        let hint = select_font_variant(&mut panel, &fonts, lang, Label::Weight, weight);
        assert!(
            paint(&mut preview, &fonts, bounds) == bold,
            "{} should use the same bold simulation",
            tr(weight, lang)
        );
        assert_eq!(hint.as_deref(), unavailable, "{}", tr(weight, lang));
    }
    let hint = select_font_variant(&mut panel, &fonts, lang, Label::Weight, Label::Normal);
    assert!(hint.is_none());

    for (field, variant) in [
        (Label::Style, Label::Italic),
        (Label::Style, Label::Oblique),
        (Label::Weight, Label::Light),
        (Label::Stretch, Label::Condensed),
    ] {
        let hint = select_font_variant(&mut panel, &fonts, lang, field, variant);
        let visibly_changed = paint(&mut preview, &fonts, bounds) != regular;
        match variant {
            Label::Italic => assert!(visibly_changed, "expected a synthesized face"),
            Label::Light | Label::Condensed => assert!(!visibly_changed),
            _ => {} // Oblique synthesis depends on the paragraph backend.
        }
        assert_eq!(
            hint.as_deref(),
            (!visibly_changed).then(|| tr(Label::FontVariantUnavailable, lang)),
            "chooser hint disagrees with rendered {}",
            tr(variant, lang)
        );
        assert!(select_font_variant(&mut panel, &fonts, lang, field, Label::Normal).is_none());
    }
    activate(
        &mut panel,
        &fonts,
        Role::ComboBox,
        tr(Label::FontFamilyPlaceholder, lang),
        Some(ActionData::Value("fixture.missing.family".into())),
    );
    let (tree, _) = panel.tree_for_tests(&fonts).unwrap().into_parts();
    for field in [Label::Style, Label::Weight, Label::Stretch] {
        assert_eq!(
            find(&tree, Role::ComboBox, tr(field, lang)).1.description(),
            Some(tr(Label::FontVariantUnavailable, lang))
        );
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
        let open = || {
            font_form(
                &model,
                Appearance::Dark,
                lang,
                &queue.producer(),
                Some(&fonts),
            )
        };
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
        let saved = model.selected_font().unwrap();
        let update = activate(
            &mut panel,
            &fonts,
            Role::Tab,
            tr(Label::DefaultFont, lang),
            None,
        );
        assert_eq!(update.close, PopupClose::None);
        assert_eq!(update.result, Some(PopupValue::Custom(EDITED)));
        assert!(model.selected_font().is_none());
        let (disabled, _) = open().tree_for_tests(&fonts).unwrap().into_parts();
        for (label, _, _) in fields {
            let node = find(&disabled, Role::ComboBox, tr(label, lang)).1;
            assert!(node.is_disabled());
            assert!(!node.supports_action(Action::Focus));
        }
        let attempt = activate(
            &mut panel,
            &fonts,
            Role::ComboBox,
            tr(Label::Style, lang),
            Some(ActionData::Value(tr(Label::Normal, lang).into())),
        );
        assert!(attempt.result.is_none());
        let restored = activate(
            &mut panel,
            &fonts,
            Role::Tab,
            tr(Label::CustomFont, lang),
            None,
        );
        assert_eq!(restored.result, Some(PopupValue::Custom(EDITED)));
        assert_eq!(model.selected_font(), Some(saved));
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
    let fonts = FontContext::new(FontMgr::new());
    let model = FontBinding::new(
        Some(&SettingsFont::default()),
        layout_fonts::families(&fonts),
        Lang::German,
    );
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
    model.mode.set_selected(0);
    let default = paint(&mut preview, &fonts, bounds);
    model.mode.set_selected(1);
    assert!(paint(&mut preview, &fonts, bounds) != default);
    select("Fira Sans");
    assert!(paint(&mut preview, &fonts, bounds) == first);
}

#[track_caller]
fn fill_alpha(
    panel: &mut PopupPanel<Caption>,
    fonts: &FontContext,
    appearance: Appearance,
    material: bool,
    control: (Role, &str),
) -> u8 {
    let (tree, _) = panel.tree_for_tests(fonts).unwrap().into_parts();
    let bounds = find(&tree, control.0, control.1).1.bounds().unwrap();
    let size = tree
        .nodes
        .iter()
        .find(|(_, n)| n.role() == Role::Document)
        .unwrap()
        .1
        .bounds()
        .unwrap();
    let mut surface =
        surfaces::raster_n32_premul((size.width() as i32, size.height() as i32)).unwrap();
    let labels =
        TextInputContextMenuLabelsHandle::new(text_input_context_menu_labels(Lang::English));
    panel
        .paint_for_tests(surface.canvas(), fonts, appearance, material, &labels)
        .unwrap();
    // A few logical pixels inside the left edge, clear of text, outlines and
    // the nested dropdown indicator. The alpha here is the control's fill.
    let sample = (
        (bounds.x0 + 4.0) as i32,
        ((bounds.y0 + bounds.y1) * 0.5) as i32,
    );
    let mut pixel = [0; 4];
    assert!(surface.canvas().read_pixels(
        &ImageInfo::new((1, 1), ColorType::RGBA8888, AlphaType::Premul),
        &mut pixel,
        4,
        sample
    ));
    pixel[3]
}

#[test]
fn panel_controls_follow_material_changes_and_high_contrast_in_both_themes() {
    let lang = Lang::English;
    let fonts = FontContext::new(FontMgr::new());
    let queue = PopupCommandQueue::new();
    let font = FontBinding::new(Some(&SettingsFont::default()), [], lang);
    let image = LayoutBackgroundBinding::new(
        SettingsLayoutBackground::Image(SettingsBackgroundImage::default()),
        lang,
    );
    for theme in [Appearance::Light, Appearance::Dark] {
        for appearance in [theme, theme.with_contrast(Contrast::Increased)] {
            let mut chooser = font_form(&font, appearance, lang, &queue.producer(), Some(&fonts));
            let mut image = image_form(&image.image, None, &image.percentages, appearance, lang);
            for (panel, role, label) in [
                (&mut image, Role::Button, Label::ChooseImage),
                (&mut chooser, Role::ComboBox, Label::FontFamilyPlaceholder),
            ] {
                let control = (role, tr(label, lang));
                let opaque = fill_alpha(panel, &fonts, appearance, false, control);
                let glass = fill_alpha(panel, &fonts, appearance, true, control);
                assert_eq!(opaque, 255);
                if appearance.has_high_contrast() {
                    assert_eq!(glass, opaque);
                } else {
                    assert!((1..128).contains(&glass), "control alpha {glass}");
                }
                assert_eq!(
                    fill_alpha(panel, &fonts, appearance, false, control),
                    opaque
                );
            }
        }
    }
}
