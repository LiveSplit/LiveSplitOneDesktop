//! Serialized color-family values and real retained-row keyboard/accessibility.
//!
//! Fixtures supply language, appearance and fonts explicitly. No popup, image
//! chooser, native window or GPU is used. Expected variants and visible controls
//! describe user behavior independently of the row's composition tables.

use crate::{
    localization::{Label, SUPPORTED_LANGUAGES},
    ui::{
        editor_controls::EditorControls,
        settings_table::{
            fills::gradient::{self, Axis, Fill},
            *,
        },
    },
};
use livesplit_core::{
    Lang,
    component::timer::DeltaGradient as SettingsDeltaGradient,
    settings::{
        BackgroundImage as SettingsBackgroundImage, Color as SettingsColor, Field,
        Gradient as SettingsGradient, LayoutBackground as SettingsLayoutBackground,
        ListGradient as SettingsListGradient, SettingsDescription, Value,
    },
};
use livesplit_gui::{
    AccessibilityBuilder, FontContext,
    accesskit::{Action, Role, TreeUpdate},
    graphics::{Rect, text::FontMgr},
    theme::{Appearance, LiveAppearance},
    widgets::{ColorValue, Table, Widget},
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
    kinds: Vec<Fill>,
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
            kinds: vec![
                Fill::Transparent,
                Fill::Plain,
                Fill::Gradient(Axis::Vertical),
                Fill::Gradient(Axis::Horizontal),
            ],
        },
        Family {
            initial: Value::ListGradient(SettingsListGradient::Same(SettingsGradient::Transparent)),
            values: list,
            kinds: vec![
                Fill::Transparent,
                Fill::Plain,
                Fill::Gradient(Axis::Vertical),
                Fill::Gradient(Axis::Horizontal),
                Fill::Alternating,
            ],
        },
        Family {
            initial: Value::DeltaGradient(SettingsDeltaGradient::Gradient(
                SettingsGradient::Transparent,
            )),
            values: delta,
            kinds: vec![
                Fill::Transparent,
                Fill::Plain,
                Fill::Gradient(Axis::Vertical),
                Fill::Gradient(Axis::Horizontal),
                Fill::Delta(None),
                Fill::Delta(Some(Axis::Vertical)),
                Fill::Delta(Some(Axis::Horizontal)),
            ],
        },
        Family {
            initial: Value::LayoutBackground(SettingsLayoutBackground::Gradient(
                SettingsGradient::Transparent,
            )),
            values: background,
            kinds: vec![
                Fill::Transparent,
                Fill::Plain,
                Fill::Gradient(Axis::Vertical),
                Fill::Gradient(Axis::Horizontal),
                Fill::Image,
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
        SettingsPanelMessages::new((), |_, _| ()),
        None,
        lang,
        &SettingsUiContext::new(&EditorControls::for_tests()),
        SettingsPanelAppearance::capture(&LiveAppearance::new(Appearance::Dark).reader()),
    )
}

#[track_caller]
fn colors(binding: &SettingBinding) -> &gradient::GradientControls {
    match &binding.control {
        SettingControl::Gradient { control } => &control.controls,
        SettingControl::LayoutBackground { control } => &control.colors,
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
                controls.select(family.kinds[selected]);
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

            assert!(
                binding
                    .current_value(&description(Value::Bool(false)), None)
                    .is_none()
            );
        }
    }
}

#[track_caller]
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
fn each_fill_row_has_one_named_focusable_preview_button() {
    let fonts = FontContext::new(FontMgr::new());
    for &lang in SUPPORTED_LANGUAGES {
        for family in families() {
            let mut panel = build(&description(family.initial), lang);
            let controls = colors(&panel.bindings[0]);
            controls.primary.set(PRIMARY);
            controls.secondary.set(SECONDARY);
            for kind in family.kinds {
                controls.select(kind);
                for width in WIDTHS {
                    panel.panel.clear_focus();
                    let tree_state = tree(&mut panel.panel, &fonts, width);
                    let buttons: Vec<_> = tree_state
                        .nodes
                        .iter()
                        .filter(|(_, node)| {
                            matches!(node.role(), Role::ComboBox | Role::Button | Role::ColorWell)
                        })
                        .collect();
                    assert_eq!(buttons.len(), 1);
                    let (id, button) = buttons[0];
                    assert_eq!(
                        button.role(),
                        if kind == Fill::Plain {
                            Role::ColorWell
                        } else {
                            Role::Button
                        }
                    );
                    assert_eq!(button.label(), Some("fixture.label"));
                    let mode = tr(kind.label(), lang);
                    let expected = match kind {
                        Fill::Plain => format!("{mode} #4080BF"),
                        Fill::Gradient(_) | Fill::Alternating => format!(
                            "{mode}, {} #4080BF, {} #FFBF4080",
                            tr(Label::StartColor, lang),
                            tr(Label::EndColor, lang),
                        ),
                        _ => mode.to_owned(),
                    };
                    assert_eq!(button.value(), Some(expected.as_str()));
                    assert_eq!(button.is_expanded(), Some(false));
                    assert!(button.supports_action(Action::Expand));
                    assert!(button.supports_action(Action::Collapse));
                    assert_eq!(
                        button.has_popup(),
                        Some(livesplit_gui::accesskit::HasPopup::Dialog)
                    );
                    assert!(panel.panel.focus_first());
                    assert_eq!(tree(&mut panel.panel, &fonts, width).focus, *id);
                }
            }
        }
    }
}

#[test]
fn switching_background_variants_preserves_fractional_image_adjustments() {
    let image = SettingsBackgroundImage {
        brightness: 0.1245,
        opacity: 0.9997,
        blur: 0.003,
        ..Default::default()
    };
    let initial = description(Value::LayoutBackground(SettingsLayoutBackground::Image(
        image,
    )));
    let panel = build(&initial, Lang::German);
    let binding = &panel.bindings[0];
    let SettingControl::LayoutBackground { control } = &binding.control else {
        panic!("the image row has its own controller");
    };
    assert!(binding.current_value(&initial, None).is_none());
    control.colors.select(Fill::Transparent);
    assert!(matches!(
        binding.current_value(&initial, None),
        Some(Value::LayoutBackground(SettingsLayoutBackground::Gradient(
            SettingsGradient::Transparent
        )))
    ));
    control.colors.select(Fill::Image);
    assert!(binding.current_value(&initial, None).is_none());
}

#[test]
fn new_gradient_stops_fade_a_solid_color_but_authored_equal_stops_are_preserved() {
    let color = SettingsColor::rgba(0.25, 0.5, 0.75, 0.5);
    let edit = |gradient| {
        let controls =
            gradient::GradientControls::from_gradient(gradient::Family::Gradient, gradient);
        controls.select(Fill::Gradient(Axis::Horizontal));
        controls.gradient()
    };
    assert_eq!(
        edit(SettingsGradient::Plain(color)),
        Some(SettingsGradient::Horizontal(
            color,
            SettingsColor {
                alpha: 0.0,
                ..color
            }
        ))
    );
    let equal = SettingsGradient::Horizontal(color, color);
    assert_eq!(edit(equal), Some(equal));
}
