//! Exercise the real fill and font forms at their measured size. AccessKit
//! actions use the same dispatch path as a mounted panel. Fixtures supply
//! languages, fonts and row models without creating windows or opening files.

use crate::{
    layout::fonts as layout_fonts,
    localization::{
        Label, SUPPORTED_LANGUAGES, color_picker_labels, text_input_context_menu_labels,
    },
    ui::settings_table::{
        bindings::font::FontBinding,
        fills::{
            gradient::{Axis, Fill, GradientBinding},
            layout_background::LayoutBackgroundBinding,
            optional_color::OptionalColorBinding,
        },
        rows::{
            editor_popup::{BROWSE, EDITED},
            fill_editor::{self, Command, FillEditor},
            font::{font_form, preview::FontPreview},
            optional_color,
        },
        tests::appearance::paint,
        tr,
    },
};
use livesplit_core::{
    Lang,
    component::timer::DeltaGradient as SettingsDeltaGradient,
    settings::{
        BackgroundImage as SettingsBackgroundImage, Color as SettingsColor, Font as SettingsFont,
        Gradient as SettingsGradient, Image as SettingsImage,
        LayoutBackground as SettingsLayoutBackground, ListGradient as SettingsListGradient, Value,
    },
};
use livesplit_gui::{
    FontContext, PopupClose, PopupCommandQueue, PopupPanel, PopupUpdate, PopupValue,
    accesskit::{self, Action, ActionData, ActionRequest, Node, NodeId, Role, TreeId, TreeUpdate},
    graphics::{AlphaType, ColorType, ImageInfo, Rect, Surface, surfaces, text::FontMgr},
    input::{KeyEvent, NamedKey},
    text_input::TextInputContextMenuLabelsHandle,
    theme::{Appearance, Contrast},
    widgets::{Event, PresetColor, format_hex, measure_button},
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
fn activate<M>(
    panel: &mut PopupPanel<M>,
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
fn optional_color_tabs_retain_the_draft_and_route_only_visible_edits() {
    let fonts = FontContext::new(FontMgr::new());
    let lang = Lang::German;
    let authored = SettingsColor::rgba(0.12345, 0.67891, 0.33333, 0.81234);
    let controls = crate::ui::editor_controls::EditorControls::for_tests();
    let model = OptionalColorBinding::new(Some(authored), lang);
    let open = || optional_color::form(&model, Appearance::Light, lang, &controls);
    let mut panel = open();
    let click =
        |panel: &mut PopupPanel<()>, mode| activate(panel, &fonts, Role::Tab, tr(mode, lang), None);
    let current = Value::OptionalColor(Some(authored));
    assert!(model.current_value(&current).is_none());

    let (tree, paths) = panel.tree_for_tests(&fonts).unwrap().into_parts();
    let initial_bounds = panel_bounds(&tree);
    let plane = find(&tree, Role::Slider, tr(Label::ColorSaturation, lang))
        .1
        .bounds()
        .unwrap();
    let sample = (plane.x1 as i32 - 6, plane.y1 as i32 - 6);
    let mut active = paint_panel(
        &mut panel,
        &fonts,
        initial_bounds,
        Appearance::Light,
        false,
        lang,
    );
    let active_color = pixel_at(&mut active, sample.0, sample.1);
    let id = find(&tree, Role::Slider, tr(Label::Opacity, lang)).0;
    let opacity_path = &paths[&id];
    assert_eq!(
        click(&mut panel, Label::NotSpecified).result,
        Some(PopupValue::Custom(EDITED))
    );
    assert!(model.current_value(&current) == Some(Value::OptionalColor(None)));
    let (tree, _) = panel.tree_for_tests(&fonts).unwrap().into_parts();
    assert_eq!(initial_bounds, panel_bounds(&tree));
    assert!(
        tree.nodes
            .iter()
            .all(|(_, n)| !matches!(n.role(), Role::Slider | Role::TextInput))
    );
    let mut inactive = paint_panel(
        &mut panel,
        &fonts,
        initial_bounds,
        Appearance::Light,
        false,
        lang,
    );
    let preview = pixel_at(&mut inactive, sample.0, sample.1);
    assert_ne!(
        preview, active_color,
        "the inactive preview reflects its disabled state"
    );
    assert_ne!(
        preview,
        pixel_at(&mut inactive, 2, sample.1),
        "the inactive preview still shows the color plane"
    );
    let stale = panel.action_for_tests(
        opacity_path,
        &ActionRequest {
            action: Action::SetValue,
            target_node: id,
            target_tree: TreeId::ROOT,
            data: Some(ActionData::NumericValue(0.0)),
        },
    );
    assert!(stale.result.is_none());
    assert!(model.current_value(&Value::OptionalColor(None)).is_none());

    // Reopening while unset keeps all four authored channels. Editing opacity
    // down to zero still specifies a custom color with its original RGB.
    let mut panel = open();
    assert_eq!(
        click(&mut panel, Label::CustomColor).result,
        Some(PopupValue::Custom(EDITED))
    );
    assert!(model.current_value(&current).is_none());
    let result = activate(
        &mut panel,
        &fonts,
        Role::Slider,
        tr(Label::Opacity, lang),
        Some(ActionData::NumericValue(0.0)),
    );
    assert_eq!(result.result, Some(PopupValue::Custom(EDITED)));
    let transparent = Value::OptionalColor(Some(SettingsColor {
        alpha: 0.0,
        ..authored
    }));
    assert!(model.current_value(&Value::OptionalColor(None)) == Some(transparent.clone()));
    assert!(model.current_value(&transparent).is_none());
    assert!(click(&mut panel, Label::CustomColor).result.is_none());
}

#[test]
fn fill_palette_rotates_in_quarter_turns_and_retains_stops_and_image_adjustments() {
    let fonts = FontContext::new(FontMgr::new());
    let first = SettingsColor::rgba(0.18, 0.33, 0.91, 1.0);
    let last = SettingsColor::rgba(0.88, 0.20, 0.56, 0.72);
    for &lang in SUPPORTED_LANGUAGES {
        let model = LayoutBackgroundBinding::new(SettingsLayoutBackground::Gradient(
            SettingsGradient::Vertical(first, last),
        ));
        let mut panel = fill_editor::form(
            &FillEditor::background(&model, None),
            Appearance::Dark,
            lang,
            &crate::ui::editor_controls::EditorControls::for_tests(),
        );
        let (initial, _) = panel.tree_for_tests(&fonts).unwrap().into_parts();
        let doc = initial
            .nodes
            .iter()
            .find(|(_, node)| node.role() == Role::Document)
            .unwrap();
        assert_eq!(initial.focus, doc.0);
        let bounds = doc.1.bounds().unwrap();
        assert_eq!(
            find(&initial, Role::Tab, tr(Label::GradientFill, lang))
                .1
                .is_selected(),
            Some(true)
        );
        let mut right = bounds.x0;
        for label in [
            Label::Transparent,
            Label::Plain,
            Label::GradientFill,
            Label::Image,
        ] {
            let tile = find(&initial, Role::Tab, tr(label, lang))
                .1
                .bounds()
                .unwrap();
            assert!(
                tile.x0 >= right && tile.x1 <= bounds.x1,
                "{tile:?} inside {bounds:?}"
            );
            right = tile.x1;
        }
        let click = |panel: &mut PopupPanel<Command>, label| {
            activate(
                panel,
                &fonts,
                if matches!(
                    label,
                    Label::RotateClockwise | Label::RotateCounterclockwise
                ) {
                    Role::Button
                } else {
                    Role::Tab
                },
                tr(label, lang),
                None,
            )
            .result
        };
        let edited = Some(PopupValue::Custom(EDITED));
        assert_eq!(click(&mut panel, Label::GradientFill), None);
        for (turn, expected, selected) in [
            (
                Label::RotateClockwise,
                SettingsGradient::Horizontal(last, first),
                Label::EndColor,
            ),
            (
                Label::RotateClockwise,
                SettingsGradient::Vertical(last, first),
                Label::EndColor,
            ),
            (
                Label::RotateClockwise,
                SettingsGradient::Horizontal(first, last),
                Label::StartColor,
            ),
            (
                Label::RotateClockwise,
                SettingsGradient::Vertical(first, last),
                Label::StartColor,
            ),
            (
                Label::RotateCounterclockwise,
                SettingsGradient::Horizontal(first, last),
                Label::StartColor,
            ),
            (
                Label::RotateCounterclockwise,
                SettingsGradient::Vertical(last, first),
                Label::EndColor,
            ),
            (
                Label::RotateCounterclockwise,
                SettingsGradient::Horizontal(last, first),
                Label::EndColor,
            ),
        ] {
            assert_eq!(click(&mut panel, turn), edited);
            assert_eq!(model.colors.gradient(), Some(expected));
            let (tree, _) = panel.tree_for_tests(&fonts).unwrap().into_parts();
            assert_eq!(
                find(&tree, Role::RadioButton, tr(selected, lang))
                    .1
                    .toggled(),
                Some(true.into())
            );
        }
        for label in [Label::Transparent, Label::Plain, Label::Image] {
            assert_eq!(click(&mut panel, label), edited);
            let (tree, _) = panel.tree_for_tests(&fonts).unwrap().into_parts();
            assert_eq!(
                tree.nodes
                    .iter()
                    .find(|(_, n)| n.role() == Role::Document)
                    .unwrap()
                    .1
                    .bounds(),
                Some(bounds)
            );
            assert_eq!(
                find(&tree, Role::Tab, tr(label, lang)).1.is_selected(),
                Some(true)
            );
            assert!(
                tree.nodes
                    .iter()
                    .all(|(_, n)| n.label() != Some(tr(Label::EndColor, lang)))
            );
        }
        let change = activate(
            &mut panel,
            &fonts,
            Role::Slider,
            tr(Label::Brightness, lang),
            Some(ActionData::NumericValue(37.0)),
        );
        assert_eq!(change.result, edited);
        // Closing while viewing an image must retain the unused direction.
        panel = fill_editor::form(
            &FillEditor::background(&model, None),
            Appearance::Dark,
            lang,
            &crate::ui::editor_controls::EditorControls::for_tests(),
        );
        assert_eq!(click(&mut panel, Label::GradientFill), edited);
        assert_eq!(
            model.colors.gradient(),
            Some(SettingsGradient::Horizontal(last, first))
        );
        assert_eq!(click(&mut panel, Label::Image), edited);
        let (tree, _) = panel.tree_for_tests(&fonts).unwrap().into_parts();
        assert_eq!(
            find(&tree, Role::Slider, tr(Label::Brightness, lang))
                .1
                .numeric_value(),
            Some(37.0)
        );
    }
}

#[test]
fn specialized_palettes_offer_alternating_rows_and_three_delta_styles() {
    let fonts = FontContext::new(FontMgr::new());
    let lang = Lang::Japanese;
    let start = SettingsGradient::Transparent;
    for (model, extra) in [
        (GradientBinding::gradient(start), None),
        (
            GradientBinding::list(SettingsListGradient::Same(start)),
            Some(Label::Alternating),
        ),
        (
            GradientBinding::delta(SettingsDeltaGradient::Gradient(start)),
            Some(Label::Delta),
        ),
    ] {
        let mut panel = fill_editor::form(
            &FillEditor::colors(&model.controls),
            Appearance::Light,
            lang,
            &crate::ui::editor_controls::EditorControls::for_tests(),
        );
        let (tree, _) = panel.tree_for_tests(&fonts).unwrap().into_parts();
        let tiles: Vec<_> = tree
            .nodes
            .iter()
            .filter(|(_, n)| n.role() == Role::Tab)
            .map(|(_, n)| n.label().unwrap())
            .collect();
        let labels: Vec<_> = [Label::Transparent, Label::Plain, Label::GradientFill]
            .into_iter()
            .chain(extra)
            .map(|label| tr(label, lang))
            .collect();
        assert_eq!(tiles, labels);
        if let Some(mode) = extra {
            activate(&mut panel, &fonts, Role::Tab, tr(mode, lang), None);
            if matches!(mode, Label::Alternating) {
                assert_eq!(model.controls.kind(), Fill::Alternating);
                let (tree, _) = panel.tree_for_tests(&fonts).unwrap().into_parts();
                find(&tree, Role::RadioButton, tr(Label::EndColor, lang));
                let (_, first, second) = model.controls.key();
                let swapped = activate(
                    &mut panel,
                    &fonts,
                    Role::Button,
                    tr(Label::SwapColors, lang),
                    None,
                );
                assert_eq!(swapped.result, Some(PopupValue::Custom(EDITED)));
                assert_eq!(model.controls.key(), (Fill::Alternating, second, first));
                assert!(
                    tree.nodes
                        .iter()
                        .all(|(_, n)| n.label() != Some(tr(Label::RotateClockwise, lang)))
                );
            } else {
                for (style, expected) in [
                    (Label::DeltaVertical, Some(Axis::Vertical)),
                    (Label::DeltaHorizontal, Some(Axis::Horizontal)),
                    (Label::DeltaPlain, None),
                ] {
                    let update = activate(&mut panel, &fonts, Role::Tab, tr(style, lang), None);
                    assert_eq!(update.result, Some(PopupValue::Custom(EDITED)));
                    assert_eq!(model.controls.kind(), Fill::Delta(expected));
                }
            }
        }
    }
}

#[test]
fn color_edits_target_the_selected_stop_in_place() {
    let fonts = FontContext::new(FontMgr::new());
    let lang = Lang::German;
    let first = SettingsColor::rgba(0.16, 0.3, 0.82, 1.0);
    let last = SettingsColor::rgba(0.93, 0.46, 0.6, 0.85);
    let model = LayoutBackgroundBinding::new(SettingsLayoutBackground::Gradient(
        SettingsGradient::Horizontal(first, last),
    ));
    for appearance in [Appearance::Dark, Appearance::Light] {
        let mut panel = fill_editor::form(
            &FillEditor::background(&model, None),
            appearance,
            lang,
            &crate::ui::editor_controls::EditorControls::for_tests(),
        );
        let (tree, _) = panel.tree_for_tests(&fonts).unwrap().into_parts();
        assert!(tree.nodes.iter().all(|(_, n)| n.has_popup().is_none()));
        let stops = find(&tree, Role::RadioGroup, tr(Label::Horizontal, lang)).1;
        assert_eq!(stops.children().len(), 2);
        for (id, (label, hex)) in stops.children().iter().zip([
            (Label::StartColor, "#294DD1"),
            (Label::EndColor, "#ED7599D9"),
        ]) {
            let (stop, node) = find(&tree, Role::RadioButton, tr(label, lang));
            assert_eq!(*id, stop);
            assert_eq!(node.value(), Some(hex));
        }
        let edit = |panel: &mut PopupPanel<Command>, role, label, value| {
            activate(panel, &fonts, role, tr(label, lang), value)
        };
        assert_eq!(
            edit(&mut panel, Role::RadioButton, Label::EndColor, None).result,
            None
        );
        let update = edit(
            &mut panel,
            Role::TextInput,
            Label::ColorHexCode,
            Some(ActionData::Value("#18ab34".into())),
        );
        assert_eq!(update.result, Some(PopupValue::Custom(EDITED)));
        assert_eq!(update.close, PopupClose::None);
        assert_eq!(model.colors.primary.get().r, first.red);
        let last_color = model.colors.secondary.get();
        assert_eq!(
            (last_color.r, last_color.g, last_color.b),
            (24.0 / 255.0, 171.0 / 255.0, 52.0 / 255.0)
        );
        assert_eq!(last_color.a, last.alpha);
        assert_eq!(
            edit(
                &mut panel,
                Role::Slider,
                Label::Opacity,
                Some(ActionData::NumericValue(37.0))
            )
            .result,
            Some(PopupValue::Custom(EDITED))
        );
        assert_eq!(model.colors.secondary.get().a, 0.37);
        assert_eq!(
            edit(
                &mut panel,
                Role::TextInput,
                Label::ColorHexCode,
                Some(ActionData::Value("#Z".into()))
            )
            .result,
            None
        );
        assert_eq!(
            edit(&mut panel, Role::RadioButton, Label::StartColor, None).result,
            None
        );
        let (tree, _) = panel.tree_for_tests(&fonts).unwrap().into_parts();
        assert_eq!(
            find(&tree, Role::TextInput, tr(Label::ColorHexCode, lang))
                .1
                .value(),
            Some("#294DD1")
        );
        let labels = color_picker_labels(lang);
        for &preset in PresetColor::ALL {
            let (_, node) = find(&tree, Role::Button, labels.presets.get(preset));
            assert_eq!(
                node.description(),
                Some(format_hex(preset.color()).as_str())
            );
        }
        let switch =
            |panel: &mut PopupPanel<Command>| edit(panel, Role::Button, Label::ColorFormat, None);
        assert_eq!(switch(&mut panel).result, None);
        let (rgb, _) = panel.tree_for_tests(&fonts).unwrap().into_parts();
        assert_eq!(
            find(&rgb, Role::TextInput, tr(Label::ColorRed, lang))
                .1
                .value(),
            Some("41")
        );
        assert_eq!(
            edit(&mut panel, Role::RadioButton, Label::EndColor, None).result,
            None
        );
        assert_eq!(switch(&mut panel).result, None);
        let (hsv, _) = panel.tree_for_tests(&fonts).unwrap().into_parts();
        find(&hsv, Role::TextInput, tr(Label::ColorSaturation, lang));
        let preset = PresetColor::Indigo.color();
        assert_eq!(
            activate(
                &mut panel,
                &fonts,
                Role::Button,
                labels.presets.get(PresetColor::Indigo),
                None
            )
            .result,
            Some(PopupValue::Custom(EDITED))
        );
        assert_eq!(model.colors.secondary.get(), preset);
        assert_eq!(model.colors.primary.get().r, first.red);
        let change = edit(&mut panel, Role::Button, Label::Transparent, None);
        assert_eq!(change.result, Some(PopupValue::Custom(EDITED)));
        assert_eq!(model.colors.secondary.get(), preset.with_alpha(0.0));
        assert_eq!(model.colors.primary.get().r, first.red);
        model
            .colors
            .secondary
            .set(livesplit_gui::widgets::ColorValue::new(
                last.red, last.green, last.blue, last.alpha,
            ));
    }
}

#[test]
fn image_form_accepts_a_file_on_the_image_button_and_excludes_the_sliders() {
    use livesplit_gui::{FileDrop, graphics::Point};
    use std::{cell::Cell, path::Path};

    let lang = Lang::English;
    let fonts = FontContext::new(FontMgr::new());
    let model = LayoutBackgroundBinding::new(SettingsLayoutBackground::Image(Default::default()));
    let mut panel = fill_editor::form(
        &FillEditor::background(&model, None),
        Appearance::Light,
        lang,
        &crate::ui::editor_controls::EditorControls::for_tests(),
    );
    let (tree, _) = panel.tree_for_tests(&fonts).unwrap().into_parts();
    let path = Path::new("test.png");
    for (role, label, release, accept) in [
        (Role::Slider, Label::Brightness, false, false),
        (Role::Button, Label::ChooseImage, false, true),
        (Role::Button, Label::ChooseImage, true, true),
    ] {
        let rect = find(&tree, role, tr(label, lang)).1.bounds().unwrap();
        let point = Point::new(
            (rect.x0 + rect.width() / 2.0) as f32,
            (rect.y0 + rect.height() / 2.0) as f32,
        );
        let target = Cell::new(None);
        let update = panel.event_for_tests(Event::FileDrop(FileDrop::new(
            point, path, release, &target,
        )));
        assert_eq!(target.get().is_some(), accept);
        if release {
            assert_eq!(update.close, PopupClose::Subtree);
            assert_eq!(update.result, Some(PopupValue::File(path.into())));
        } else {
            assert_eq!(update.close, PopupClose::None);
            assert_eq!(update.result, None);
        }
    }
}

#[test]
fn image_form_fits_both_captions_and_keeps_adjustments_when_browsing() {
    let fonts = FontContext::new(FontMgr::new());
    for &lang in SUPPORTED_LANGUAGES {
        let model = LayoutBackgroundBinding::new(SettingsLayoutBackground::Image(
            SettingsBackgroundImage::default(),
        ));
        let open = || {
            fill_editor::form(
                &FillEditor::background(&model, None),
                Appearance::Light,
                lang,
                &crate::ui::editor_controls::EditorControls::for_tests(),
            )
        };
        for caption in [Label::ChooseImage, Label::ChangeImage] {
            let mut panel = open();
            let (tree, _) = panel.tree_for_tests(&fonts).unwrap().into_parts();
            let label = tr(caption, lang);
            let button = find(&tree, Role::Button, label).1.bounds().unwrap();
            assert_eq!(
                tree.nodes.iter().any(|(_, node)| node.role() == Role::Label
                    && node.value() == Some(tr(Label::ImagePreviewUnavailable, lang))),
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

#[track_caller]
fn panel_bounds(tree: &TreeUpdate) -> accesskit::Rect {
    tree.nodes
        .iter()
        .find(|(_, n)| n.role() == Role::Document)
        .unwrap()
        .1
        .bounds()
        .unwrap()
}

#[track_caller]
fn paint_panel<M>(
    panel: &mut PopupPanel<M>,
    fonts: &FontContext,
    bounds: accesskit::Rect,
    appearance: Appearance,
    material: bool,
    lang: Lang,
) -> Surface {
    let mut surface =
        surfaces::raster_n32_premul((bounds.width().ceil() as i32, bounds.height().ceil() as i32))
            .unwrap();
    let labels = TextInputContextMenuLabelsHandle::new(text_input_context_menu_labels(lang));
    panel
        .paint_for_tests(surface.canvas(), fonts, appearance, material, &labels)
        .unwrap();
    surface
}

#[track_caller]
fn pixel_at(surface: &mut Surface, x: i32, y: i32) -> [u8; 4] {
    let mut pixel = [0; 4];
    assert!(surface.canvas().read_pixels(
        &ImageInfo::new((1, 1), ColorType::RGBA8888, AlphaType::Premul),
        &mut pixel,
        4,
        (x, y)
    ));
    pixel
}

#[test]
fn fill_color_controls_have_one_inset_and_both_dividers_reach_the_panel_edges() {
    let lang = Lang::German;
    let fonts = FontContext::new(FontMgr::new());
    let model = GradientBinding::list(SettingsListGradient::Same(SettingsGradient::Transparent));
    for appearance in [Appearance::Dark, Appearance::Light] {
        let mut panel = fill_editor::form(
            &FillEditor::colors(&model.controls),
            appearance,
            lang,
            &crate::ui::editor_controls::EditorControls::for_tests(),
        );
        let style = appearance.color_picker_style();
        let inset = f64::from(style.popup_padding);
        for mode in [Label::Plain, Label::GradientFill, Label::Alternating] {
            activate(&mut panel, &fonts, Role::Tab, tr(mode, lang), None);
            let (tree, _) = panel.tree_for_tests(&fonts).unwrap().into_parts();
            let bounds = panel_bounds(&tree);
            let plane = find(&tree, Role::Slider, tr(Label::ColorSaturation, lang))
                .1
                .bounds()
                .unwrap();
            let opacity = find(&tree, Role::Slider, tr(Label::Opacity, lang))
                .1
                .bounds()
                .unwrap();
            assert_eq!((plane.x0, plane.x1), (inset, bounds.x1 - inset));
            assert_eq!(opacity.x1, plane.x1);

            // Read both separator rows relative to the controls on either
            // side. Sampling just inside the panel border avoids its outline.
            let first_preset = tr(Label::ColorRed, lang);
            let swatch = find(&tree, Role::Button, first_preset).1.bounds().unwrap();
            let mut surface = paint_panel(&mut panel, &fonts, bounds, appearance, false, lang);
            for y in [
                plane.y1 + inset,
                swatch.y0 - f64::from(style.section_gap) - 1.0,
            ] {
                let y = y as i32;
                let middle = (bounds.width() / 2.0) as i32;
                let divider = pixel_at(&mut surface, middle, y);
                assert_ne!(divider, pixel_at(&mut surface, middle, y - 1));
                for x in [1, bounds.width() as i32 - 2] {
                    assert_eq!(pixel_at(&mut surface, x, y), divider);
                }
            }
        }
    }
}

/// Render the actual panel, then read a pixel relative to the image's
/// accessible bounds. Sampling the middle scanline avoids antialiased edges.
#[track_caller]
fn image_pixel(
    panel: &mut PopupPanel<Command>,
    fonts: &FontContext,
    lang: Lang,
    x: f64,
) -> [u8; 4] {
    let (tree, _) = panel.tree_for_tests(fonts).unwrap().into_parts();
    let rect = find(&tree, Role::Image, tr(Label::ImagePreview, lang))
        .1
        .bounds()
        .unwrap();
    let mut surface = paint_panel(
        panel,
        fonts,
        panel_bounds(&tree),
        Appearance::Dark,
        false,
        lang,
    );
    pixel_at(
        &mut surface,
        (rect.x0 + rect.width() * x) as i32,
        (rect.y0 + rect.height() * 0.5) as i32,
    )
}

#[test]
fn saved_and_replacement_images_preview_live_brightness_opacity_and_blur() {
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
    let model =
        LayoutBackgroundBinding::new(SettingsLayoutBackground::Image(SettingsBackgroundImage {
            image: *saved.id(),
            brightness: 1.0,
            opacity: 1.0,
            blur: 0.0,
        }));
    let editor = FillEditor::background(&model, Some(saved));
    let open = || {
        fill_editor::form(
            &editor,
            Appearance::Dark,
            lang,
            &crate::ui::editor_controls::EditorControls::for_tests(),
        )
    };
    let mut panel = open();
    let adjust = |panel: &mut PopupPanel<Command>, label, percent| {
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
    assert!(model.image.select_image_bytes(replacement));
    assert_eq!(
        image_pixel(&mut open(), &fonts, lang, 0.5),
        [0, 255, 0, 255]
    );
}

/// Exercise the mounted chooser through focus and ordinary row navigation.
/// The initial value may be absent (a font missing from the catalogue).
#[track_caller]
fn choose_font(
    panel: &mut PopupPanel<()>,
    fonts: &FontContext,
    label: &str,
    value: &str,
) -> PopupUpdate {
    let (tree, paths) = panel.tree_for_tests(fonts).unwrap().into_parts();
    let (id, combo) = find(&tree, Role::ComboBox, label);
    let mut update = panel.action_for_tests(
        &paths[&id],
        &ActionRequest {
            action: Action::Focus,
            target_node: id,
            target_tree: TreeId::ROOT,
            data: None,
        },
    );
    if combo.is_disabled() || combo.value() == Some(value) {
        return update;
    }

    let mut first = None;
    loop {
        update = panel.event_for_tests(Event::KeyboardInput(&KeyEvent::press_for_tests(
            NamedKey::ArrowDown,
        )));
        let tree = panel.tree_for_tests(fonts).unwrap().into_parts().0;
        let current = find(&tree, Role::ComboBox, label).1.value().unwrap();
        if current == value {
            return update;
        }
        assert_ne!(
            first.as_deref(),
            Some(current),
            "requested font option must exist"
        );
        first.get_or_insert_with(|| current.to_owned());
    }
}

#[track_caller]
fn select_font_variant(
    panel: &mut PopupPanel<()>,
    fonts: &FontContext,
    lang: Lang,
    field: Label,
    variant: Label,
) -> Option<String> {
    let name = tr(field, lang);
    let update = choose_font(panel, fonts, name, tr(variant, lang));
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
    choose_font(
        &mut panel,
        &fonts,
        tr(Label::FontFamilyPlaceholder, lang),
        "fixture.missing.family",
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
            let update = choose_font(&mut panel, &fonts, label, selection.as_str());
            assert_eq!(update.close, PopupClose::None);
            assert_eq!(update.result, Some(PopupValue::Custom(EDITED)));
            assert_eq!(handle.selected_index(), Some(index));
            assert_eq!(
                choose_font(&mut panel, &fonts, label, selection.as_str()).result,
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
        let attempt = choose_font(
            &mut panel,
            &fonts,
            tr(Label::Style, lang),
            tr(Label::Normal, lang),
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
fn fill_alpha<M>(
    panel: &mut PopupPanel<M>,
    fonts: &FontContext,
    appearance: Appearance,
    material: bool,
    control: (Role, &str),
) -> u8 {
    let (tree, _) = panel.tree_for_tests(fonts).unwrap().into_parts();
    let bounds = find(&tree, control.0, control.1).1.bounds().unwrap();
    let mut surface = paint_panel(
        panel,
        fonts,
        panel_bounds(&tree),
        appearance,
        material,
        Lang::English,
    );
    // A few logical pixels inside the left edge, clear of text, outlines and
    // the nested dropdown indicator. The alpha here is the control's fill.
    pixel_at(
        &mut surface,
        (bounds.x0 + 4.0) as i32,
        ((bounds.y0 + bounds.y1) * 0.5) as i32,
    )[3]
}

#[test]
fn panel_controls_follow_material_changes_and_high_contrast_in_both_themes() {
    let lang = Lang::English;
    let fonts = FontContext::new(FontMgr::new());
    let queue = PopupCommandQueue::new();
    let font = FontBinding::new(Some(&SettingsFont::default()), [], lang);
    let image = LayoutBackgroundBinding::new(SettingsLayoutBackground::Image(
        SettingsBackgroundImage::default(),
    ));
    for theme in [Appearance::Light, Appearance::Dark] {
        for appearance in [theme, theme.with_contrast(Contrast::Increased)] {
            let mut chooser = font_form(&font, appearance, lang, &queue.producer(), Some(&fonts));
            let mut image = fill_editor::form(
                &FillEditor::background(&image, None),
                appearance,
                lang,
                &crate::ui::editor_controls::EditorControls::for_tests(),
            );
            #[track_caller]
            fn check<M>(
                panel: &mut PopupPanel<M>,
                fonts: &FontContext,
                appearance: Appearance,
                control: (Role, &str),
            ) {
                let opaque = fill_alpha(panel, fonts, appearance, false, control);
                let glass = fill_alpha(panel, fonts, appearance, true, control);
                assert_eq!(opaque, 255);
                if appearance.has_high_contrast() {
                    assert_eq!(glass, opaque);
                } else {
                    assert!((1..128).contains(&glass), "control alpha {glass}");
                }
                assert_eq!(fill_alpha(panel, fonts, appearance, false, control), opaque);
            }
            check(
                &mut image,
                &fonts,
                appearance,
                (Role::Button, tr(Label::ChooseImage, lang)),
            );
            check(
                &mut chooser,
                &fonts,
                appearance,
                (Role::ComboBox, tr(Label::FontFamilyPlaceholder, lang)),
            );
        }
    }
}
