//! Windowless clip and capture forwarding through settings visibility wrappers.

use crate::windows::settings_table::{DropdownSelectionVisibility, ToggleVisibility, TooltipLabel};
use livesplit_gui::{
    PopupCommandQueue,
    skia_safe::Rect,
    theme::Appearance,
    widgets::{Align, DropdownHandle, Event, ToggleHandle, Tooltip, Update, Widget},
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

    let selected = DropdownHandle::new(["fixture.shown", "fixture.hidden"], Some(0));
    let mut dropdown = DropdownSelectionVisibility::new(probe.clone(), selected.clone(), &[0]);
    dropdown.set_viewport(clip);

    assert_eq!(probe.0.get(), clip);
    assert!(dropdown.captures_pointer());

    selected.set_selected(Some(1));
    dropdown.set_viewport(clip);

    assert!(probe.0.get().is_empty());
    assert!(!dropdown.captures_pointer());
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
