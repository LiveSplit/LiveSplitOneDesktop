//! The color picker as assistive technology sees it, and the actions it
//! performs on it.
//!
//! The hue and opacity strips are sliders, the format button a button, the
//! channel fields text inputs named by the caller's labels rather than their
//! painted abbreviations, and the swatches buttons with a localized color name
//! and the exact hex code as their description. The saturation and
//! brightness axes each expose a numeric value in every input format.
//!
//! The published focus follows keyboard and pointer navigation. Actions
//! publish colors as the matching pointer and keyboard input do.

use crate::{
    AccessibilityBuilder,
    accessibility::rect_to_accesskit,
    accesskit::{Action, ActionData, ActionRequest, Live, Node, NodeId, Role},
    graphics::{Rect, color::editing::format_hex},
    popup::{
        PopupUpdate,
        content::color_picker::{
            ColorPickerPopup,
            channel::Channel,
            fields::model::ColorPickerMode,
            navigation::{ColorAction, Target},
            palette::{Palette, Preset},
        },
    },
    text::editor::accessibility::FieldDocument,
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
            [FORMAT] => Self::Action(ColorAction::Format),
            [EYEDROPPER] => Self::Action(ColorAction::Sample),
            [COPY_COLOR] => Self::Action(ColorAction::Copy),
            [INPUTS, i] if i < fields => Self::Field(i),
            [SWATCHES, i] => Self::Action(ColorAction::Preset(palette.get(i)?)),
            _ => return None,
        })
    }
}

impl ColorPickerPopup {
    pub(crate) fn accessibility_nodes(&self, builder: &mut AccessibilityBuilder) -> Vec<NodeId> {
        self.accessibility_at(builder, &mut Vec::new())
    }

    pub(crate) fn accessibility_at(
        &self,
        builder: &mut AccessibilityBuilder,
        path: &mut Vec<usize>,
    ) -> Vec<NodeId> {
        // Inline and standalone controls publish the same relative paths. Only
        // the ancestry differs, preserving stable IDs beside the fill controls.
        let geometry = self.geometry();
        let mut nodes = Vec::new();
        let mut push = |builder: &mut AccessibilityBuilder, suffix: &[usize], mut node: Node| {
            let target = Target::from_path(suffix, self.inputs.borrow().count(), geometry.palette);
            if target.is_some() {
                node.add_action(Action::Focus);
            }
            let depth = path.len();
            path.extend_from_slice(suffix);
            let id = if let Some(Target::Field(index)) = target {
                let inputs = self.inputs.borrow();
                builder.push_text_input(
                    path,
                    node,
                    inputs.accessible_field(index),
                    inputs.validation_error(index, &self.request.labels),
                    &mut nodes,
                )
            } else {
                let id = builder.push_node(path, node, Vec::new());
                nodes.push(id);
                id
            };
            path.truncate(depth);
            if target.is_some() && target == self.focused_target() {
                builder.set_focus(id);
            }
            id
        };
        let width = self.request.logical_width as f32;
        let height = self.popup_height() as f32;
        let labels = &self.request.labels;

        for (path, channel) in [
            (HUE, Channel::Hue),
            (OPACITY, Channel::Opacity),
            (SATURATION, Channel::Saturation),
            (BRIGHTNESS, Channel::Brightness),
        ] {
            let rect = Target::Channel(channel).rect(self);
            let value = f64::from(channel.read(self.draft));
            let mut node = Node::new(Role::Slider);
            node.set_label(channel.label(labels));
            node.set_bounds(rect_to_accesskit(rect));
            node.set_numeric_value(value.round());
            node.set_value(format!("{}{}", value.round(), channel.unit()));
            node.set_min_numeric_value(0.0);
            node.set_max_numeric_value(f64::from(channel.max()));
            node.set_numeric_value_step(1.0);
            node.add_action(Action::Increment);
            node.add_action(Action::Decrement);
            node.add_action(Action::SetValue);
            push(builder, &[path], node);
        }

        let mut format = Node::new(Role::Button);
        format.set_label(ColorAction::Format.label(labels));
        format.set_value(match self.inputs.borrow().mode() {
            ColorPickerMode::Rgb => "RGB",
            ColorPickerMode::Hsv => "HSV",
            ColorPickerMode::Hex => "HEX",
        });
        format.set_bounds(rect_to_accesskit(geometry.mode_button_rect(width, height)));
        format.add_action(Action::Click);
        push(builder, &[FORMAT], format);

        for (path, action) in [
            (EYEDROPPER, ColorAction::Sample),
            (COPY_COLOR, ColorAction::Copy),
        ] {
            let mut button = Node::new(Role::Button);
            button.set_label(action.label(labels));
            button.set_bounds(rect_to_accesskit(Target::Action(action).rect(self)));
            if action == ColorAction::Copy {
                button.set_value(self.current_color().to_string());
                ColorButtonEditing::describe(&mut button);
            }
            button.add_action(Action::Click);
            push(builder, &[path], button);
        }

        if self.copy_confirmed() {
            let mut status = Node::new(Role::Status);
            status.set_label(labels.color_copied.as_str());
            status.set_live(Live::Polite);
            push(builder, &[COPY_STATUS], status);
        }

        let mode = self.inputs.borrow().mode();

        for index in 0..self.inputs.borrow().count() {
            let mut node = Node::new(Role::TextInput);
            node.set_label(mode.input_label(index, labels));
            node.set_value(format!(
                "{}{}",
                self.inputs.borrow().text(index),
                self.inputs.borrow().unit(index)
            ));
            node.set_bounds(rect_to_accesskit(geometry.input_rect(index, width, height)));
            node.add_action(Action::SetValue);
            push(builder, &[INPUTS, index], node);
        }

        for (index, preset) in geometry.palette.iter().enumerate() {
            let mut node = Node::new(Role::Button);
            node.set_label(preset.name(labels));
            if let Preset::Color(color) = preset {
                node.set_description(format_hex(color.color()));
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
        let Some(target) =
            Target::from_path(path, self.inputs.borrow().count(), self.geometry().palette)
        else {
            return PopupUpdate::none();
        };
        if request.action == Action::Focus {
            return PopupUpdate::from(self.focus(Some(target), true));
        }

        let mut update = match (target, request.action, &request.data) {
            (Target::Channel(channel), action, data) => {
                let next = match (action, data) {
                    (Action::Increment, _) => channel.stepped(self.draft, 1.0),
                    (Action::Decrement, _) => channel.stepped(self.draft, -1.0),
                    (Action::SetValue, Some(ActionData::NumericValue(next)))
                        if next.is_finite() =>
                    {
                        *next as f32
                    }
                    _ => return PopupUpdate::none(),
                };
                self.publish_draft(channel.write(self.draft, next))
            }
            (Target::Action(action), Action::Click, _) => self.activate_action(action),
            (Target::Action(ColorAction::Copy), _, _) => {
                let bounds = target.rect(self);
                let Some(edit) = self.swatch_editing.accessibility(request, bounds) else {
                    return PopupUpdate::none();
                };
                self.apply_swatch_edit(edit)
            }
            (
                Target::Field(index),
                Action::SetTextSelection,
                Some(ActionData::SetTextSelection(selection)),
            ) => {
                let offsets = {
                    let inputs = self.inputs.borrow();
                    let field = inputs.accessible_field(index);
                    field
                        .document
                        .selection(field.input, request.target_node, selection)
                };
                let Some((anchor, caret)) = offsets else {
                    return PopupUpdate::none();
                };
                self.focus(Some(target), true);
                self.inputs
                    .borrow_mut()
                    .set_accessibility_selection(index, anchor, caret);
                PopupUpdate::from(true)
            }
            (Target::Field(index), Action::SetValue, Some(ActionData::Value(text))) => {
                self.focus(Some(target), true);
                self.inputs.borrow_mut().replace_text(index, text);
                self.apply_text_input_state()
            }
            _ => return PopupUpdate::none(),
        };
        // A client can operate a control without first sending Focus. Record
        // only supported actions, so malformed requests leave the editor alone.
        update.redraw_popup |= self.focus(Some(target), true);
        update
    }
}
