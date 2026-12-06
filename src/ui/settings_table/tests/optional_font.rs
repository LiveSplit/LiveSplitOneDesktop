//! Optional-setting drafts, font choices and real retained-row keyboard contracts.
//!
//! Fixtures assemble tables with explicit language/appearance and CPU fonts. They
//! never discover fonts for the font selector, open a popup or use native windows.
//! Assertions cover values and visible focus targets, not private callback order.

use crate::{
    localization::{self, Label, SUPPORTED_LANGUAGES},
    ui::{editor_controls::EditorControls, settings_table::*},
};
use livesplit_core::{
    Lang,
    settings::{
        Color as SettingsColor, Field, Font as SettingsFont, FontStretch as SettingsFontStretch,
        FontStyle as SettingsFontStyle, FontWeight as SettingsFontWeight,
        Gradient as SettingsGradient, SettingsDescription, Value,
    },
};
use livesplit_gui::{
    AccessibilityBuilder, FontContext,
    accesskit::{
        Action, ActionData, ActionRequest, HasPopup, Invalid, Live, Role, TreeId, TreeUpdate,
    },
    graphics::{Rect, text::FontMgr},
    text_input::TextInputSpinDirection,
    theme::{Appearance, LiveAppearance},
    widgets::{Table, TextInputChrome, TextInputHandle, ToggleHandle, Widget},
};

fn description(value: Value) -> SettingsDescription {
    SettingsDescription::with_fields(vec![Field::new("fixture".into(), "".into(), value)])
}

fn build(value: Value, lang: Lang, appearance: Appearance) -> BuiltSettingsPanel<()> {
    build_settings_panel(
        &description(value),
        SettingsPanelMessages::new((), |_, _| ()),
        None,
        lang,
        &SettingsUiContext::new(&EditorControls::for_tests()),
        SettingsPanelAppearance::capture(&LiveAppearance::new(appearance).reader()),
    )
}

fn edit(handle: &TextInputHandle<SettingTextChrome>, text: &str) {
    handle.with_field_mut(|field| {
        field.input.select_all();
        field.input.insert_text(text);
    });
}

#[test]
fn optional_strings_keep_empty_and_unicode_drafts_distinct_from_disabled() {
    let panel = build(Value::OptionalString(None), Lang::German, Appearance::Dark);
    let binding = &panel.bindings[0];
    let SettingControl::OptionalText { control } = &binding.control else {
        panic!("the optional string fixture has text controls");
    };

    let absent = description(Value::OptionalString(None));

    for text in ["", "  ", "é 中文 draft"] {
        edit(&control.handle, text);
        assert!(binding.current_value(&absent, None).is_none());
        control.enabled.set(true);
        let expected = Value::OptionalString(Some(text.into()));
        assert!(binding.current_value(&absent, None) == Some(expected.clone()));

        assert!(
            binding
                .current_value(&description(expected.clone()), None)
                .is_none()
        );

        assert!(!binding.has_invalid_input(&absent));
        control.enabled.set(false);

        assert!(
            binding.current_value(&description(expected), None)
                == Some(Value::OptionalString(None))
        );

        assert_eq!(control.handle.text(), text);
    }

    control.enabled.set(true);

    assert!(
        binding
            .current_value(&description(Value::Bool(false)), None)
            .is_none()
    );
}

#[test]
fn optional_unsigned_validation_ignores_hidden_drafts_and_preserves_numeric_bounds() {
    let panel = build(
        Value::OptionalUInt(Some(42)),
        Lang::German,
        Appearance::Dark,
    );

    let binding = &panel.bindings[0];
    let SettingControl::OptionalText { control } = &binding.control else {
        panic!("the optional unsigned fixture has text controls");
    };

    let initial = description(Value::OptionalUInt(Some(42)));

    for text in ["", "-1", "18446744073709551616", "1.5"] {
        edit(&control.handle, text);
        assert!(binding.has_invalid_input(&initial));
        assert!(binding.current_value(&initial, None).is_none());
        control.enabled.set(false);
        assert!(!binding.has_invalid_input(&initial));
        assert!(binding.current_value(&initial, None) == Some(Value::OptionalUInt(None)));
        control.enabled.set(true);
        assert_eq!(control.handle.text(), text);
    }

    for (text, value) in [(" 0 ", 0), ("18446744073709551615", u64::MAX)] {
        edit(&control.handle, text);
        assert!(!binding.has_invalid_input(&initial));
        assert!(binding.current_value(&initial, None) == Some(Value::OptionalUInt(Some(value))));

        assert!(
            binding
                .current_value(&description(Value::OptionalUInt(Some(value))), None)
                .is_none()
        );

        control.handle.with_field_mut(|field| {
            let direction = if value == 0 {
                TextInputSpinDirection::Decrement
            } else {
                TextInputSpinDirection::Increment
            };

            assert!(!field.data.apply_spin(&mut field.input, direction));
        });
        assert_eq!(control.handle.text(), text);
    }
}

#[test]
fn font_choices_retain_unavailable_families_and_drafts_across_override_toggles() {
    for &lang in SUPPORTED_LANGUAGES {
        let mut expected = SettingsFont {
            family: "fixture.unavailable".into(),
            ..Default::default()
        };

        let initial = description(Value::Font(Some(expected.clone())));
        let panel = build(initial.fields[0].value.clone(), lang, Appearance::Dark);
        let binding = &panel.bindings[0];
        let SettingControl::Font { control } = &binding.control else {
            panic!("the font fixture has font controls");
        };

        assert_eq!(control.family.items(), ["fixture.unavailable"]);
        assert!(binding.current_value(&initial, None).is_none());

        for (handle, index) in [
            (&control.style, 2),
            (&control.weight, 9),
            (&control.stretch, 6),
        ] {
            handle.set_selected(Some(index));
        }

        expected.style = SettingsFontStyle::Oblique;
        expected.weight = SettingsFontWeight::Black;
        expected.stretch = SettingsFontStretch::Expanded;
        assert!(binding.current_value(&initial, None) == Some(Value::Font(Some(expected.clone()))));
        control.mode.set_selected(0);
        assert!(binding.current_value(&initial, None) == Some(Value::Font(None)));
        control.mode.set_selected(1);

        assert!(
            binding
                .current_value(&description(Value::Font(Some(expected.clone()))), None)
                .is_none()
        );

        control.style.set_selected(None);
        assert!(binding.current_value(&initial, None).is_none());
        control.style.set_selected(Some(2));
        control.family.set_selected(None);
        expected.family.clear();
        assert!(binding.current_value(&initial, None) == Some(Value::Font(Some(expected))));

        assert!(
            binding
                .current_value(&description(Value::Bool(false)), None)
                .is_none()
        );
    }
}

#[track_caller]
fn tree(panel: &mut Table<()>, fonts: &FontContext, width: f32) -> TreeUpdate {
    // Logical client bounds cover compact and wide settings hosts without windows.
    let bounds = Rect::from_wh(width, 600.0);
    panel.layout(fonts, bounds).expect("CPU rows lay out");
    let mut builder = AccessibilityBuilder::new("fixture", bounds);
    let mut nodes = Vec::new();
    panel.append_accessibility(&mut builder, &mut Vec::new(), &mut nodes);
    builder.finish(nodes).into_parts().0
}

#[track_caller]
fn override_toggle(binding: &SettingBinding) -> ToggleHandle {
    match &binding.control {
        SettingControl::OptionalText { control } => control.enabled.clone(),
        _ => panic!("the fixture contains an optional text control"),
    }
}

#[test]
fn retained_optional_rows_keep_visible_control_order_and_geometry_in_every_language() {
    let fonts = FontContext::new(FontMgr::new());

    for &lang in SUPPORTED_LANGUAGES {
        for appearance in [Appearance::Dark, Appearance::Light] {
            for initial in [Value::OptionalString(None), Value::OptionalUInt(None)] {
                let mut retained = build(initial.clone(), lang, appearance);
                let enabled = override_toggle(&retained.bindings[0]);

                for width in [360.0, 800.0] {
                    for show in [false, true, false, true] {
                        retained.panel.clear_focus();
                        enabled.set(show);
                        let snapshot = tree(&mut retained.panel, &fonts, width);
                        let controls: Vec<_> = snapshot
                            .nodes
                            .iter()
                            .filter(|(_, node)| {
                                matches!(node.role(), Role::Switch | Role::TextInput | Role::Button)
                            })
                            .collect();
                        assert_eq!(controls.len(), 1 + usize::from(show));
                        assert_eq!(controls[0].1.role(), Role::Switch);
                        let (caption, _) = snapshot
                            .nodes
                            .iter()
                            .find(|(_, node)| {
                                node.role() == Role::Label && node.value() == Some("fixture")
                            })
                            .unwrap();
                        assert!(
                            controls
                                .iter()
                                .all(|(_, node)| node.labelled_by() == [*caption])
                        );

                        let status = snapshot
                            .nodes
                            .iter()
                            .find(|(_, node)| node.role() == Role::Status);
                        let invalid = show && matches!(initial, Value::OptionalUInt(_));
                        assert_eq!(status.is_some(), invalid);
                        if let Some((id, status)) = status {
                            let error = localization::resolve(Label::EnterUnsignedInteger, lang);
                            assert_eq!(status.label(), Some(error));
                            assert_eq!(status.live(), Some(Live::Polite));
                            let field = &controls[1].1;
                            assert_eq!(field.invalid(), Some(Invalid::True));
                            assert_eq!(field.error_message(), Some(*id));
                            assert_eq!(field.description(), Some(error));
                        }
                        for (_, node) in controls.iter().skip(1) {
                            assert_eq!(node.role(), Role::TextInput);
                        }

                        // An enabled empty unsigned draft is invalid and cannot
                        // be serialized as Some. Compare the same visible draft,
                        // not a None value that would construct a disabled row.
                        let mut fresh = build(initial.clone(), lang, appearance);
                        override_toggle(&fresh.bindings[0]).set(show);
                        tree(&mut fresh.panel, &fonts, width);
                        let actual = retained
                            .panel
                            .measure(&fonts, width)
                            .expect("retained rows measure");
                        let expected = fresh
                            .panel
                            .measure(&fonts, width)
                            .expect("fresh rows measure");

                        assert_eq!(
                            (actual.width, actual.height),
                            (expected.width, expected.height),
                            "language {}, visible {show}, width {width}",
                            localization::locale(lang),
                        );

                        assert!(retained.panel.focus_first());

                        for (index, (id, _)) in controls.iter().enumerate() {
                            assert_eq!(tree(&mut retained.panel, &fonts, width).focus, *id);

                            if index + 1 < controls.len() {
                                assert!(retained.panel.advance_focus_within(false));
                            }
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn font_row_is_one_named_dialog_button_as_wide_as_the_color_swatch() {
    let fonts = FontContext::new(FontMgr::new());
    for &lang in SUPPORTED_LANGUAGES {
        let mut panel = build(
            Value::Font(Some(SettingsFont {
                family: "fixture.family".into(),
                ..Default::default()
            })),
            lang,
            Appearance::Light,
        );
        let mut color = build(
            Value::Color(SettingsColor::white()),
            lang,
            Appearance::Light,
        );
        let SettingControl::Font { control } = &panel.bindings[0].control else {
            panic!("the font row owns its model");
        };
        for width in [360.0, 800.0] {
            let color_tree = tree(&mut color.panel, &fonts, width);
            let swatch = color_tree
                .nodes
                .iter()
                .find(|(_, n)| n.role() == Role::ColorWell)
                .unwrap()
                .1
                .bounds()
                .unwrap();
            for (mode, name) in [(0, tr(Label::DefaultFont, lang)), (1, "fixture.family")] {
                control.mode.set_selected(mode);
                panel.panel.clear_focus();
                assert!(panel.panel.focus_first());
                let snapshot = tree(&mut panel.panel, &fonts, width);
                let buttons: Vec<_> = snapshot
                    .nodes
                    .iter()
                    .filter(|(_, n)| matches!(n.role(), Role::Button | Role::Switch))
                    .collect();
                let [(id, button)] = buttons.as_slice() else {
                    panic!("one control opens the font chooser");
                };
                assert_eq!(button.role(), Role::Button);
                assert_eq!(button.label(), Some("fixture"));
                assert_eq!(button.value(), Some(name));
                assert_eq!(snapshot.focus, *id);
                let bounds = button.bounds().unwrap();
                assert_eq!((bounds.x0, bounds.x1), (swatch.x0, swatch.x1));
            }
        }
    }
}

#[test]
fn optional_color_row_exposes_one_full_width_chooser_in_both_modes() {
    let fonts = FontContext::new(FontMgr::new());
    for &lang in SUPPORTED_LANGUAGES {
        let mut row = build(Value::OptionalColor(None), lang, Appearance::Light);
        let mut required = build(
            Value::Color(SettingsColor::white()),
            lang,
            Appearance::Light,
        );
        let SettingControl::OptionalColor { control } = &row.bindings[0].control else {
            panic!("the optional color row retains its draft");
        };
        // Unset keeps its localized value even with a translucent custom
        // draft retained for the next mode switch.
        control.color.set(control.color.get().with_alpha(0.5));
        for width in [360.0, 800.0] {
            let normal = tree(&mut required.panel, &fonts, width);
            let bounds = normal
                .nodes
                .iter()
                .find(|(_, n)| n.role() == Role::ColorWell)
                .unwrap()
                .1
                .bounds()
                .unwrap();
            for (mode, expected) in [(0, tr(Label::NotSpecified, lang)), (1, "#FFFFFF80")] {
                control.mode.set_selected(mode);
                row.panel.clear_focus();
                assert!(row.panel.focus_first());
                let snapshot = tree(&mut row.panel, &fonts, width);
                let mut controls = snapshot
                    .nodes
                    .iter()
                    .filter(|(_, n)| matches!(n.role(), Role::ColorWell | Role::Switch));
                let (id, button) = controls.next().unwrap();
                assert!(controls.next().is_none());
                assert_eq!(button.role(), Role::ColorWell);
                assert_eq!(button.has_popup(), Some(HasPopup::Dialog));
                assert_eq!(button.label(), Some("fixture"));
                assert_eq!(button.value(), Some(expected));
                assert_eq!(snapshot.focus, *id);
                let rect = button.bounds().unwrap();
                assert_eq!((rect.x0, rect.x1), (bounds.x0, bounds.x1));
            }
        }
    }
}

#[test]
fn accessible_paste_changes_only_single_color_settings_and_applies_the_row() {
    let fonts = FontContext::new(FontMgr::new());
    let color = SettingsColor::rgba(1.0, 0.0, 0.0, 0.0);
    let white = SettingsColor::white();
    let gradient = SettingsGradient::Vertical(white, color);
    for (initial, expected) in [
        (Value::Color(white), Some(Value::Color(color))),
        (
            Value::OptionalColor(None),
            Some(Value::OptionalColor(Some(color))),
        ),
        (
            Value::Gradient(SettingsGradient::Plain(white)),
            Some(Value::Gradient(SettingsGradient::Plain(color))),
        ),
        (Value::Gradient(gradient), None),
    ] {
        let mut row = build(initial.clone(), Lang::German, Appearance::Light);
        let bounds = Rect::from_wh(520.0, 360.0);
        row.panel.layout(&fonts, bounds).unwrap();
        assert!(row.panel.focus_first());
        let mut builder = AccessibilityBuilder::new("fixture", bounds);
        let mut nodes = Vec::new();
        row.panel
            .append_accessibility(&mut builder, &mut Vec::new(), &mut nodes);
        let (tree, paths) = builder.finish(nodes).into_parts();
        let (id, node) = tree.nodes.iter().find(|(id, _)| *id == tree.focus).unwrap();
        assert_eq!(
            node.role(),
            if expected.is_some() {
                Role::ColorWell
            } else {
                Role::Button
            }
        );
        assert_eq!(node.supports_action(Action::SetValue), expected.is_some());
        let menu = row.panel.editing().map(|c| c.availability);
        assert_eq!(
            menu.map(|m| m.can_copy),
            expected
                .as_ref()
                .map(|_| !matches!(initial, Value::OptionalColor(None)))
        );
        let update = row.panel.handle_accessibility_action(
            &paths[id],
            &ActionRequest {
                action: Action::SetValue,
                target_node: *id,
                target_tree: TreeId::ROOT,
                data: Some(ActionData::Value("#f000".into())),
            },
        );
        assert_eq!(
            update.message.is_some(),
            expected.is_some() && !matches!(initial, Value::Color(_))
        );
        assert!(row.bindings[0].current_value(&description(initial), None) == expected);
        assert!(row.panel.frame_request().deadline.is_none());
    }
}
