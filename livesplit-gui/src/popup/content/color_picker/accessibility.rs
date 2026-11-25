//! The color picker as assistive technology sees it, and the actions it
//! performs on it.
//!
//! The hue and opacity strips are sliders, the format button a button, the
//! channel fields text inputs named by the caller's labels rather than their
//! painted abbreviations, and the swatches buttons named by their hex codes,
//! a technical notation that needs no translation. The saturation and
//! brightness axes each expose a numeric value in every input format.
//!
//! The focused field is the focus, as it is what typing edits. Actions
//! publish colors as the matching pointer and keyboard input do.

use crate::{
    AccessibilityBuilder, PopupValue,
    accessibility::rect_to_accesskit,
    accesskit::{Action, ActionData, ActionRequest, Live, Node, NodeId, Role},
    graphics::{
        Rect,
        color::editing::{ColorValue, PickedColor, format_hex},
    },
    popup::{
        PopupClose, PopupUpdate,
        content::color_picker::{
            ColorPickerPopup,
            fields::model::ColorPickerMode,
            navigation::{Channel, ColorAction, Target},
            palette::{Palette, Preset},
        },
    },
    widgets::ColorButtonEditing,
};

/// The first path segment of each control.
const HUE: usize = 0;
const OPACITY: usize = 1;
const FORMAT: usize = 2;
const INPUTS: usize = 3;
const SWATCHES: usize = 4;

const SATURATION: usize = 5;
const BRIGHTNESS: usize = 6;
const EYEDROPPER: usize = 7;
const COPY_COLOR: usize = 8;
const COPY_STATUS: usize = 9;

impl Target {
    pub(crate) fn from_path(path: &[usize], fields: usize, palette: Palette) -> Option<Self> {
        Some(match *path {
            [HUE] => Self::Channel(Channel::Hue),
            [OPACITY] => Self::Channel(Channel::Opacity),
            [SATURATION] => Self::Channel(Channel::Saturation),
            [BRIGHTNESS] => Self::Channel(Channel::Brightness),
            [FORMAT] => Self::Format,
            [EYEDROPPER] => Self::Action(ColorAction::Sample),
            [COPY_COLOR] => Self::Action(ColorAction::Copy),
            [INPUTS, i] if i < fields => Self::Field(i),
            [SWATCHES, i] if i < palette.count() => Self::Swatch(i),
            _ => return None,
        })
    }
}

/// An embedded editor participates in its parent widget's keyboard focus
/// chain. A standalone popup lets its text controller report field focus.
pub(crate) enum Focus {
    Standalone,
    Embedded(Option<Target>),
}

impl ColorPickerPopup {
    pub(crate) fn accessibility_nodes(&self, builder: &mut AccessibilityBuilder) -> Vec<NodeId> {
        self.accessibility_at(builder, &mut Vec::new(), Focus::Standalone)
    }

    pub(crate) fn accessibility_at(
        &self,
        builder: &mut AccessibilityBuilder,
        path: &mut Vec<usize>,
        focus: Focus,
    ) -> Vec<NodeId> {
        // Inline and standalone controls publish the same relative paths. Only
        // the ancestry differs, preserving stable IDs beside the fill controls.
        let geometry = self.geometry();
        let mut nodes = Vec::new();
        let mut push = |builder: &mut AccessibilityBuilder, suffix: &[usize], mut node: Node| {
            let target = Target::from_path(suffix, self.inputs.count(), geometry.palette);
            if matches!(focus, Focus::Embedded(_)) && target.is_some() {
                node.add_action(Action::Focus);
            }
            let depth = path.len();
            path.extend_from_slice(suffix);
            let id = if let Some(Target::Field(index)) = target {
                builder.push_text_input(
                    path,
                    node,
                    self.inputs.validation_error(index, &self.request.labels),
                    &mut nodes,
                )
            } else {
                let id = builder.push_node(path, node, Vec::new());
                nodes.push(id);
                id
            };
            path.truncate(depth);
            if let Focus::Embedded(Some(focused)) = focus
                && target == Some(focused)
            {
                builder.set_focus(id);
            }
            id
        };
        let width = self.request.logical_width as f32;
        let height = self.popup_height() as f32;
        let labels = &self.request.labels;

        for (path, label, channel) in [
            (HUE, &labels.hue, Channel::Hue),
            (OPACITY, &labels.opacity, Channel::Opacity),
            (SATURATION, &labels.saturation, Channel::Saturation),
            (BRIGHTNESS, &labels.brightness, Channel::Brightness),
        ] {
            let rect = Target::Channel(channel).rect(self);
            let value = f64::from(channel.read(self.draft));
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
            node.set_max_numeric_value(f64::from(channel.max()));
            node.set_numeric_value_step(1.0);
            node.add_action(Action::Increment);
            node.add_action(Action::Decrement);
            node.add_action(Action::SetValue);
            push(builder, &[path], node);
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
        push(builder, &[FORMAT], format);

        for (path, action, label) in [
            (EYEDROPPER, ColorAction::Sample, &labels.eyedropper),
            (COPY_COLOR, ColorAction::Copy, &labels.copy_color),
        ] {
            let mut button = Node::new(Role::Button);
            button.set_label(label.as_str());
            button.set_bounds(rect_to_accesskit(Target::Action(action).rect(self)));
            if action == ColorAction::Copy {
                button.set_value(self.current_color().to_string());
                ColorButtonEditing::describe(&mut button);
            }
            button.add_action(Action::Focus);
            button.add_action(Action::Click);
            let id = push(builder, &[path], button);
            if matches!(focus, Focus::Standalone) && self.focused_action == Some(action) {
                builder.set_focus(id);
            }
        }

        if self.copy_confirmed() {
            let mut status = Node::new(Role::Status);
            status.set_label(labels.color_copied.as_str());
            status.set_live(Live::Polite);
            push(builder, &[COPY_STATUS], status);
        }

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
            let id = push(builder, &[INPUTS, index], node);

            if self.inputs.focused() == Some(index) {
                builder.set_focus(id);
            }
        }

        for (index, preset) in geometry.palette.iter().enumerate() {
            let mut node = Node::new(Role::Button);
            match preset {
                Preset::Color(color) => node.set_label(format_hex(color)),
                Preset::Transparent => node.set_label(labels.transparent.as_str()),
            }
            node.set_bounds(rect_to_accesskit(
                geometry.swatch_rect(index, width, height),
            ));
            node.add_action(Action::Click);
            push(builder, &[SWATCHES, index], node);
        }

        // A group keeps the controls together under one bounds.
        let mut group = Node::new(Role::Group);
        group.set_bounds(rect_to_accesskit(Rect::from_xywh(
            self.origin.x,
            self.origin.y,
            width,
            height,
        )));
        vec![builder.push_node(path, group, nodes)]
    }

    pub(crate) fn handle_accessibility_request(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> PopupUpdate {
        if let Some(Target::Channel(channel)) =
            Target::from_path(path, self.inputs.count(), self.geometry().palette)
        {
            let current = f64::from(channel.read(self.draft)).round();
            let next = match (request.action, &request.data) {
                (Action::Increment, _) => current + 1.0,
                (Action::Decrement, _) => current - 1.0,
                (Action::SetValue, Some(ActionData::NumericValue(next))) if next.is_finite() => {
                    *next
                }
                _ => return PopupUpdate::none(),
            };
            return self.publish_draft(channel.write(self.draft, next as f32));
        }

        if let Some(Target::Action(action)) =
            Target::from_path(path, self.inputs.count(), self.geometry().palette)
        {
            if action == ColorAction::Copy {
                let rect = Target::Action(action).rect(self);
                if let Some(edit) = self.swatch_editing.accessibility(request, rect) {
                    return self.apply_swatch_edit(edit);
                }
            }
            return match request.action {
                Action::Click => self.activate_action(action),
                Action::Focus => {
                    self.clear_text_input_focus();
                    self.set_action_focus(Some(action));
                    PopupUpdate::redraw_popup()
                }
                _ => PopupUpdate::none(),
            };
        }

        match (path, request.action) {
            ([FORMAT], Action::Click) => {
                self.inputs.next_mode(self.draft);
                PopupUpdate::redraw_popup()
            }
            ([INPUTS, index], Action::Focus) if *index < self.inputs.count() => {
                self.set_action_focus(None);
                PopupUpdate::from(self.inputs.focus(*index))
            }
            ([INPUTS, index], Action::SetValue) if *index < self.inputs.count() => {
                let Some(ActionData::Value(text)) = &request.data else {
                    return PopupUpdate::none();
                };

                self.inputs.replace_text(*index, text);
                self.apply_text_input_state()
            }
            ([SWATCHES, index], Action::Click) => self.choose_preset(*index),
            _ => PopupUpdate::none(),
        }
    }

    /// Make `color` the picker's, its fields following, and publish it to the
    /// owner if it changed, as pointer edits do.
    pub(crate) fn publish_color(&mut self, color: ColorValue) -> PopupUpdate {
        self.publish_draft(self.draft.with_color(color))
    }

    pub(crate) fn publish_draft(&mut self, draft: PickedColor) -> PopupUpdate {
        let previous = std::mem::replace(&mut self.draft, draft);
        let changed = previous.color() != draft.color();
        // The fields follow the color; the popup redraws for the change anyway.
        let drafts_changed = self.sync_inputs_from_color(false);

        if !changed {
            return PopupUpdate::from(drafts_changed || previous != draft);
        }

        PopupUpdate {
            result: Some(PopupValue::Color(self.current_color())),
            redraw_popup: true,
            redraw_owner: true,
            close: PopupClose::None,
        }
    }
}
