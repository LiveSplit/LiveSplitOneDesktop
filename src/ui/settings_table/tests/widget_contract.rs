//! Windowless contracts for settings cells: clip and capture forwarding and hover help.

use crate::ui::{
    editor_controls::EditorControls,
    settings_table::{
        SettingsPanelAppearance, SettingsPanelMessages, SettingsUiContext, ToggleVisibility,
        controls::tooltip_label::TooltipLabel, rows::build_setting_row,
    },
};
use livesplit_core::{
    Lang,
    settings::{
        Color as SettingsColor, Field, Gradient as SettingsGradient,
        LayoutBackground as SettingsLayoutBackground, Value,
    },
};
use livesplit_gui::{
    FontContext, PopupCommandQueue,
    graphics::{Rect, text::FontMgr},
    input::{Key, KeyEvent},
    theme::{Appearance, LiveAppearance},
    widgets::{Align, Event, ToggleHandle, Tooltip, Update, Widget},
};
use std::{cell::Cell, rc::Rc};

#[derive(Clone, Default)]
struct Probe(Rc<Cell<Rect>>);

impl Widget for Probe {
    fn handle_event(&mut self, _: Event<'_>) -> Update<()> {
        Update::none()
    }

    fn set_viewport(&mut self, viewport: Rect) {
        self.0.set(viewport);
    }

    fn captures_pointer(&self) -> bool {
        true
    }
}

#[test]
fn visibility_wrappers_forward_clips_and_suspend_hidden_capture() {
    let clip = Rect::from_xywh(5.0, 10.0, 100.0, 80.0);
    let probe = Probe::default();
    let visible = ToggleHandle::new(true);
    let mut toggled = ToggleVisibility::new(probe.clone(), visible.clone());
    toggled.set_viewport(clip);

    assert_eq!(probe.0.get(), clip);
    assert!(toggled.captures_pointer());

    visible.set(false);
    toggled.set_viewport(clip);

    assert!(probe.0.get().is_empty());
    assert!(!toggled.captures_pointer());
}

#[test]
fn both_tooltip_label_variants_preserve_the_child_widget_contract() {
    let clip = Rect::from_wh(100.0, 80.0);
    let probe = Probe::default();
    let commands = PopupCommandQueue::new();
    let mut variants = [
        TooltipLabel::Plain(Align::new(probe.clone())),
        TooltipLabel::WithTooltip(Tooltip::new_with_style(
            probe.clone(),
            "fixture.help",
            Appearance::Dark.tooltip_style(),
            &commands.producer(),
        )),
    ];

    for wrapper in &mut variants {
        probe.0.set(Rect::new_empty());
        wrapper.set_viewport(clip);

        assert_eq!(probe.0.get(), clip);
        assert!(wrapper.captures_pointer());
    }
}

#[test]
fn picker_rows_schedule_help_only_on_labels_with_a_description() {
    let fonts = FontContext::new(FontMgr::new());
    let queue = PopupCommandQueue::new();
    let controls = EditorControls::new(queue.producer());
    let owner = LiveAppearance::new(Appearance::Light);
    let bounds = Rect::from_wh(180.0, 32.0);

    for description in ["", "fixture.description"] {
        for value in [
            Value::Color(SettingsColor::white()),
            Value::OptionalColor(Some(SettingsColor::white())),
            Value::OptionalColor(None),
            Value::Gradient(SettingsGradient::Transparent),
            Value::LayoutBackground(SettingsLayoutBackground::Gradient(
                SettingsGradient::Transparent,
            )),
            Value::Font(None),
        ] {
            let (mut row, _) = build_setting_row(
                &Field::new("fixture.label".into(), description.into(), value),
                &SettingsPanelMessages::new((), |_, _| ()),
                None,
                Lang::English,
                &SettingsUiContext::new(&controls),
                &SettingsPanelAppearance::capture(&owner.reader()),
            );
            for (cell, shows_help) in [
                (row.label.as_mut(), !description.is_empty()),
                (row.value.as_mut(), false),
            ] {
                cell.measure(&fonts, bounds.width()).unwrap();
                cell.layout(&fonts, bounds).unwrap();
                cell.handle_event(Event::PointerPosition {
                    position: bounds.center(),
                });
                assert_eq!(cell.frame_request().deadline.is_some(), shows_help);
            }
        }
    }
}

#[test]
fn settings_popup_buttons_claim_space_when_scheduling_their_panel() {
    let fonts = FontContext::new(FontMgr::new());
    let controls = EditorControls::for_tests();
    let owner = LiveAppearance::new(Appearance::Light);
    let space = KeyEvent::press_for_tests(Key::Character(" ".into()));
    for value in [
        Value::OptionalColor(None),
        Value::Gradient(SettingsGradient::Transparent),
        Value::Font(None),
    ] {
        let (mut row, _) = build_setting_row(
            &Field::new("fixture.label".into(), "".into(), value),
            &SettingsPanelMessages::new((), |_, _| ()),
            None,
            Lang::English,
            &SettingsUiContext::new(&controls),
            &SettingsPanelAppearance::capture(&owner.reader()),
        );
        row.value
            .layout(&fonts, Rect::from_wh(180.0, 32.0))
            .unwrap();
        assert!(row.value.focus_first());
        let update = row.value.handle_event(Event::KeyboardInput(&space));
        assert!(update.key_handled);
        assert!(update.message.is_none());
        assert!(row.value.frame_request().deadline.is_some());
    }
}
