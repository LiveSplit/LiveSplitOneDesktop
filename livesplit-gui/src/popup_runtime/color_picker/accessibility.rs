//! The color picker as assistive technology sees it, and the actions it
//! performs on it.
//!
//! The hue and opacity strips are sliders, the format button a button, the
//! channel fields text inputs named by the caller's labels rather than their
//! painted abbreviations, and the swatches buttons named by their hex codes,
//! a technical notation that needs no translation. The saturation and
//! brightness area is left out: it sets the two values the saturation and
//! brightness fields of the HSV format set by name, which a screen reader
//! can use instead of a position on an area. The preview is decorative.
//!
//! The focused field is the focus, as it is what typing edits. Actions
//! publish colors as the matching pointer and keyboard input do.

use crate::{
    AccessibilityBuilder, PopupValue,
    accessibility::rect_to_accesskit,
    accesskit::{Action, ActionData, ActionRequest, Node, NodeId, Role},
    color_model::{ColorValue, PREDEFINED_COLORS, format_hex, hsv_to_rgb, rgb_to_hsv},
    graphics::Rect,
    popup_runtime::{
        PopupClose, PopupUpdate,
        color_picker::{ColorPickerPopup, input_model::ColorPickerMode},
    },
};

/// The first path segment of each control.
const HUE: usize = 0;
const OPACITY: usize = 1;
const FORMAT: usize = 2;
const INPUTS: usize = 3;
const SWATCHES: usize = 4;

/// How far one increment moves the hue slider, in degrees, and the opacity
/// slider, in percent: the fields' own whole units.
const HUE_STEP: f64 = 1.0;
const OPACITY_STEP: f64 = 1.0;
const HUE_MAX: f64 = 360.0;
const PERCENT_MAX: f64 = 100.0;

impl ColorPickerPopup {
    pub(crate) fn accessibility_nodes(&self, builder: &mut AccessibilityBuilder) -> Vec<NodeId> {
        let width = self.request.logical_width as f32;
        let height = self.popup_height() as f32;
        let geometry = self.geometry();
        let labels = &self.request.labels;
        let color = self.current_color();
        let (hue, _, _) = rgb_to_hsv(color);
        let mut nodes = Vec::new();

        for (path, label, rect, value, max, step) in [
            (
                HUE,
                &labels.hue,
                geometry.hue_rect(width, height),
                f64::from(hue),
                HUE_MAX,
                HUE_STEP,
            ),
            (
                OPACITY,
                &labels.opacity,
                geometry.alpha_rect(width, height),
                f64::from(color.a) * PERCENT_MAX,
                PERCENT_MAX,
                OPACITY_STEP,
            ),
        ] {
            let mut node = Node::new(Role::Slider);
            node.set_label(label.as_str());
            node.set_bounds(rect_to_accesskit(rect));
            node.set_numeric_value(value.round());
            node.set_value(format!(
                "{}{unit}",
                value.round(),
                unit = if path == HUE { "°" } else { "%" }
            ));
            node.set_min_numeric_value(0.0);
            node.set_max_numeric_value(max);
            node.set_numeric_value_step(step);
            node.add_action(Action::Increment);
            node.add_action(Action::Decrement);
            node.add_action(Action::SetValue);
            nodes.push(builder.push_node(&[path], node, Vec::new()));
        }

        let mut format = Node::new(Role::Button);
        format.set_label(labels.format.as_str());
        format.set_value(match self.inputs.mode() {
            ColorPickerMode::Rgb => "RGB",
            ColorPickerMode::Hsv => "HSV",
            ColorPickerMode::Hex => "HEX",
        });
        format.set_bounds(rect_to_accesskit(geometry.mode_button_rect(width, height)));
        format.add_action(Action::Click);
        nodes.push(builder.push_node(&[FORMAT], format, Vec::new()));

        let mode = self.inputs.mode();

        for index in 0..self.inputs.count() {
            let mut node = Node::new(Role::TextInput);
            node.set_label(mode.input_label(index, labels));
            node.set_value(format!(
                "{}{}",
                self.inputs.text(index),
                self.inputs.unit(index)
            ));
            node.set_bounds(rect_to_accesskit(geometry.input_rect(index, width, height)));
            node.add_action(Action::Focus);
            node.add_action(Action::SetValue);
            let id = builder.push_node(&[INPUTS, index], node, Vec::new());

            if self.inputs.focused() == Some(index) {
                builder.set_focus(id);
            }

            nodes.push(id);
        }

        for (index, swatch) in PREDEFINED_COLORS.iter().enumerate() {
            let mut node = Node::new(Role::Button);
            node.set_label(format_hex(*swatch));
            node.set_bounds(rect_to_accesskit(
                geometry.swatch_rect(index, width, height),
            ));
            node.add_action(Action::Click);
            nodes.push(builder.push_node(&[SWATCHES, index], node, Vec::new()));
        }

        // A group keeps the controls together under one bounds.
        let mut group = Node::new(Role::Group);
        group.set_bounds(rect_to_accesskit(Rect::from_wh(width, height)));
        vec![builder.push_node(&[], group, nodes)]
    }

    pub(crate) fn handle_accessibility_request(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> PopupUpdate {
        let color = self.current_color();

        match (path, request.action) {
            ([HUE | OPACITY], Action::Increment | Action::Decrement | Action::SetValue) => {
                let control = path[0];
                let (hue, saturation, value) = rgb_to_hsv(color);
                let (current, step, max) = if control == HUE {
                    (f64::from(hue), HUE_STEP, HUE_MAX)
                } else {
                    (f64::from(color.a) * PERCENT_MAX, OPACITY_STEP, PERCENT_MAX)
                };
                let next = match (request.action, &request.data) {
                    (Action::Increment, _) => current.round() + step,
                    (Action::Decrement, _) => current.round() - step,
                    (_, Some(ActionData::NumericValue(next))) => *next,
                    _ => return PopupUpdate::none(),
                }
                .clamp(0.0, max) as f32;

                let next_color = if control == HUE {
                    let (r, g, b) = hsv_to_rgb(next, saturation, value);
                    color.with_rgb(r, g, b)
                } else {
                    color.with_alpha(next / PERCENT_MAX as f32)
                };
                self.publish_color(next_color)
            }
            ([FORMAT], Action::Click) => {
                self.inputs.next_mode(color);
                PopupUpdate::redraw_popup()
            }
            ([INPUTS, index], Action::Focus) if *index < self.inputs.count() => {
                PopupUpdate::from(self.inputs.focus(*index))
            }
            ([INPUTS, index], Action::SetValue) if *index < self.inputs.count() => {
                let Some(ActionData::Value(text)) = &request.data else {
                    return PopupUpdate::none();
                };

                self.inputs.replace_text(*index, text);
                self.apply_text_input_state()
            }
            ([SWATCHES, index], Action::Click) => match PREDEFINED_COLORS.get(*index) {
                Some(&swatch) => {
                    let focus_changed = self.clear_text_input_focus();
                    let mut update = self.publish_color(swatch);
                    update.redraw_popup |= focus_changed;
                    update
                }
                None => PopupUpdate::none(),
            },
            _ => PopupUpdate::none(),
        }
    }

    /// Make `color` the picker's, its fields following, and publish it to the
    /// owner if it changed, as pointer edits do.
    fn publish_color(&mut self, color: ColorValue) -> PopupUpdate {
        let changed = self.set_color(color);
        // The fields follow the color; the popup redraws for the change anyway.
        let drafts_changed = self.sync_inputs_from_color(false);

        if !changed {
            return PopupUpdate::from(drafts_changed);
        }

        PopupUpdate {
            result: Some(PopupValue::Color(self.current_color())),
            redraw_popup: true,
            redraw_owner: true,
            close: PopupClose::None,
        }
    }
}
