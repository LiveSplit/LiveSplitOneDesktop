//! Serialized color-family values and real retained-row keyboard/accessibility.
//!
//! Fixtures supply language, appearance and fonts explicitly. No popup, image
//! chooser, native window or GPU is used. Expected variants and visible controls
//! describe user behavior independently of the row's composition tables.

use crate::{
    localization::{self, SUPPORTED_LANGUAGES},
    windows::settings_table::*,
};
use livesplit_gui::{
    PopupCommandQueue,
    accesskit::{Role, TreeUpdate},
    graphics::text::FontMgr,
    theme::LiveAppearance,
};

// Binary-exact channels keep the fixture focused on value ordering and retention.
const PRIMARY: ColorValue = ColorValue::new(0.25, 0.5, 0.75, 1.0);
const SECONDARY: ColorValue = ColorValue::new(1.0, 0.75, 0.25, 0.5);
// Logical client bounds cover wide and compact embedding editors.
const WIDTHS: [f32; 2] = [800.0, 520.0];
const HEIGHT: f32 = 600.0;

struct Family {
    initial: Value,
    values: Vec<Value>,
    color_counts: &'static [usize],
    labels: [Label; 2],
}

fn families() -> [Family; 4] {
    let primary = SettingsColor::rgba(PRIMARY.r, PRIMARY.g, PRIMARY.b, PRIMARY.a);
    let secondary = SettingsColor::rgba(SECONDARY.r, SECONDARY.g, SECONDARY.b, SECONDARY.a);
    let gradients = [
        SettingsGradient::Transparent,
        SettingsGradient::Plain(primary),
        SettingsGradient::Vertical(primary, secondary),
        SettingsGradient::Horizontal(primary, secondary),
    ];
    let mut list: Vec<_> = gradients
        .iter()
        .copied()
        .map(|gradient| Value::ListGradient(SettingsListGradient::Same(gradient)))
        .collect();
    list.push(Value::ListGradient(SettingsListGradient::Alternating(
        primary, secondary,
    )));
    let mut delta: Vec<_> = gradients
        .iter()
        .copied()
        .map(|gradient| Value::DeltaGradient(SettingsDeltaGradient::Gradient(gradient)))
        .collect();
    delta.extend([
        Value::DeltaGradient(SettingsDeltaGradient::DeltaPlain),
        Value::DeltaGradient(SettingsDeltaGradient::DeltaVertical),
        Value::DeltaGradient(SettingsDeltaGradient::DeltaHorizontal),
    ]);
    let mut background: Vec<_> = gradients
        .iter()
        .copied()
        .map(|gradient| Value::LayoutBackground(SettingsLayoutBackground::Gradient(gradient)))
        .collect();
    background.push(Value::LayoutBackground(SettingsLayoutBackground::Image(
        SettingsBackgroundImage::default(),
    )));
    [
        Family {
            initial: Value::Gradient(SettingsGradient::Transparent),
            values: gradients.into_iter().map(Value::Gradient).collect(),
            color_counts: &[0, 1, 2, 2],
            labels: [Label::GradientColor, Label::GradientSecondaryColor],
        },
        Family {
            initial: Value::ListGradient(SettingsListGradient::Same(SettingsGradient::Transparent)),
            values: list,
            color_counts: &[0, 1, 2, 2, 2],
            labels: [
                Label::ListGradientPrimaryColor,
                Label::ListGradientSecondaryColor,
            ],
        },
        Family {
            initial: Value::DeltaGradient(SettingsDeltaGradient::Gradient(
                SettingsGradient::Transparent,
            )),
            values: delta,
            color_counts: &[0, 1, 2, 2, 0, 0, 0],
            labels: [
                Label::DeltaGradientPrimaryColor,
                Label::DeltaGradientSecondaryColor,
            ],
        },
        Family {
            initial: Value::LayoutBackground(SettingsLayoutBackground::Gradient(
                SettingsGradient::Transparent,
            )),
            values: background,
            color_counts: &[0, 1, 2, 2, 0],
            labels: [
                Label::BackgroundPrimaryColor,
                Label::BackgroundSecondaryColor,
            ],
        },
    ]
}

fn description(value: Value) -> SettingsDescription {
    SettingsDescription::with_fields(vec![Field::new("fixture.label".into(), "".into(), value)])
}

fn build(description: &SettingsDescription, lang: Lang) -> BuiltSettingsPanel<()> {
    build_settings_panel(
        description,
        SettingsPanelMessages::new((), |_| ()),
        None,
        lang,
        &SettingsUiContext::new(&PopupCommandQueue::new().producer()),
        SettingsPanelAppearance::capture(&LiveAppearance::new(Appearance::Dark).reader()),
    )
}

fn colors(binding: &SettingBinding) -> &gradient::GradientControls {
    match binding {
        SettingBinding::Gradient { control, .. } => &control.controls,
        SettingBinding::LayoutBackground { control, .. } => &control.colors,
        _ => panic!("the fixture builds only color-family rows"),
    }
}

#[test]
fn all_gradient_variants_round_trip_and_retain_hidden_edited_colors() {
    for &lang in SUPPORTED_LANGUAGES {
        for family in families() {
            let initial = description(family.initial);
            let panel = build(&initial, lang);
            let binding = &panel.bindings[0];
            let controls = colors(binding);
            controls.primary.set(PRIMARY);
            controls.secondary.set(SECONDARY);

            for (selected, expected) in family.values.into_iter().enumerate() {
                controls.kind.set_selected(Some(selected));
                let update = binding.current_value(&initial, None);

                if expected == initial.fields[0].value {
                    assert!(update.is_none());
                } else {
                    assert!(update == Some(expected.clone()));
                }

                assert!(
                    binding
                        .current_value(&description(expected), None)
                        .is_none()
                );

                assert!(!binding.has_invalid_input(&initial));
                assert_eq!(controls.primary.get(), PRIMARY);
                assert_eq!(controls.secondary.get(), SECONDARY);
            }

            controls.kind.set_selected(None);
            assert!(binding.current_value(&initial, None).is_none());

            assert!(
                binding
                    .current_value(&description(Value::Bool(false)), None)
                    .is_none()
            );
        }
    }
}

fn tree(panel: &mut Table<()>, fonts: &FontContext, width: f32) -> TreeUpdate {
    let bounds = Rect::from_wh(width, HEIGHT);
    panel
        .layout(fonts, bounds)
        .expect("the retained table lays out without a window");
    let mut builder = AccessibilityBuilder::new("fixture", bounds);
    let mut nodes = Vec::new();
    panel.append_accessibility(&mut builder, &mut Vec::new(), &mut nodes);
    builder.finish(nodes).into_parts().0
}

#[test]
fn variant_visibility_labels_geometry_and_tab_order_follow_retained_controls() {
    let fonts = FontContext::new(FontMgr::new());

    for &lang in SUPPORTED_LANGUAGES {
        for family in families() {
            let mut panel = build(&description(family.initial), lang);
            let kind = colors(&panel.bindings[0]).kind.clone();

            for width in WIDTHS {
                for (selected, expected) in family.values.iter().enumerate() {
                    panel.panel.clear_focus();
                    kind.set_selected(Some(selected));
                    let initial_tree = tree(&mut panel.panel, &fonts, width);
                    let interactive: Vec<_> = initial_tree
                        .nodes
                        .iter()
                        .filter(|(_, node)| {
                            matches!(node.role(), Role::ComboBox | Role::Button | Role::TextInput)
                        })
                        .collect();

                    let image = matches!(
                        expected,
                        Value::LayoutBackground(SettingsLayoutBackground::Image(_))
                    );

                    // The existing image chooser is mouse-only and publishes no
                    // accessible/focusable node. Its separate widget issue is
                    // recorded; retain the dropdown plus three editable fields
                    // here without adding keyboard behavior in a structural edit.
                    let expected_count =
                        1 + family.color_counts[selected] + if image { 3 } else { 0 };
                    assert_eq!(interactive.len(), expected_count);
                    assert_eq!(interactive[0].1.role(), Role::ComboBox);

                    if image {
                        for label in [Label::Brightness, Label::Opacity, Label::Blur] {
                            assert!(
                                initial_tree
                                    .nodes
                                    .iter()
                                    .any(|(_, node)| node.label() == Some(tr(label, lang)))
                            );
                        }
                    }

                    for (index, label) in family
                        .labels
                        .iter()
                        .take(family.color_counts[selected])
                        .enumerate()
                    {
                        assert_eq!(interactive[index + 1].1.label(), Some(tr(*label, lang)));
                    }

                    let measure = panel.panel.measure(&fonts, width).unwrap();
                    // Captions use actual font metrics, so different localized
                    // variants need not have identical heights. Switching a
                    // retained row must match constructing that same variant.
                    let mut fresh = build(&description(expected.clone()), lang);
                    let expected_measure = fresh.panel.measure(&fonts, width).unwrap();

                    assert_eq!(
                        (measure.width, measure.height),
                        (expected_measure.width, expected_measure.height),
                        "variant {selected}, language {}, width {width}",
                        localization::locale(lang)
                    );

                    assert!(panel.panel.focus_first());

                    for (index, (id, _)) in interactive.iter().enumerate() {
                        assert_eq!(tree(&mut panel.panel, &fonts, width).focus, *id);

                        if index + 1 < interactive.len() {
                            assert!(panel.panel.advance_focus_within(false));
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn background_percentage_validation_is_active_only_for_the_image_variant() {
    let initial = description(Value::LayoutBackground(SettingsLayoutBackground::Image(
        SettingsBackgroundImage::default(),
    )));
    let panel = build(&initial, Lang::German);
    let binding = &panel.bindings[0];
    let SettingBinding::LayoutBackground { control, .. } = binding else {
        panic!("the image row has its own controller");
    };

    for invalid in ["101", "-1", "fixture.invalid", ""] {
        control.brightness.with_field_mut(|field| {
            field.input.select_all();
            field.input.insert_text(invalid);
        });
        assert!(binding.has_invalid_input(&initial));
        assert!(binding.current_value(&initial, None).is_none());
        control.colors.kind.set_selected(Some(0));
        assert!(!binding.has_invalid_input(&initial));
        assert!(matches!(
            binding.current_value(&initial, None),
            Some(Value::LayoutBackground(SettingsLayoutBackground::Gradient(
                SettingsGradient::Transparent
            )))
        ));
        control.colors.kind.set_selected(Some(4));
    }

    for (handle, text) in [
        (&control.brightness, " 25 "),
        (&control.opacity, "100"),
        (&control.blur, "0"),
    ] {
        handle.with_field_mut(|field| {
            field.input.select_all();
            field.input.insert_text(text);
        });
    }

    assert!(!binding.has_invalid_input(&initial));
    assert!(matches!(binding.current_value(&initial, None),
        Some(Value::LayoutBackground(SettingsLayoutBackground::Image(image)))
        if image.brightness == 0.25 && image.opacity == 1.0 && image.blur == 0.0));
}
