//! Shared picker controls and their logical bounds. A keyboard stop, pointer
//! hit and accessible slider use the same channel and its displayed units.
//! Both hosts route focus and edits here. The surrounding widget tree determines
//! where Tab goes after leaving an embedded picker.

use crate::{
    graphics::{Point, Rect},
    interaction::events::{Key, NamedKey},
    popup::{
        PopupUpdate,
        content::color_picker::{
            ColorPickerPopup, channel::Channel, fields::model::ColorPickerMode, palette::Preset,
        },
    },
    widgets::ColorPickerLabels,
};

/// Activation has one implementation per button, regardless of its input source.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ColorAction {
    Sample,
    Copy,
    Format,
    Preset(Preset),
}

impl ColorAction {
    /// The spoken name and immediate hover help identify the same icon.
    pub(crate) fn label(self, labels: &ColorPickerLabels) -> &str {
        match self {
            Self::Sample => &labels.eyedropper,
            Self::Copy => &labels.copy_color,
            Self::Format => &labels.format,
            Self::Preset(preset) => preset.name(labels),
        }
    }
}

/// The two axes of the color plane share a tab stop, as do the preset swatches.
/// Arrow keys choose the axis or swatch within each group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Target {
    Channel(Channel),
    Field(usize),
    Action(ColorAction),
}

impl Target {
    /// Each host enters and advances through this one order in either direction.
    fn tab_stops(fields: usize) -> impl DoubleEndedIterator<Item = Self> {
        [
            Self::Channel(Channel::Saturation),
            Self::Action(ColorAction::Sample),
            Self::Action(ColorAction::Copy),
            Self::Channel(Channel::Hue),
            Self::Channel(Channel::Opacity),
        ]
        .into_iter()
        .chain((0..fields).map(Self::Field))
        .chain([
            Self::Action(ColorAction::Format),
            Self::Action(ColorAction::Preset(Preset::FIRST)),
        ])
    }

    fn tab_stop(self) -> Self {
        match self {
            Self::Channel(Channel::Brightness) => Self::Channel(Channel::Saturation),
            Self::Action(ColorAction::Preset(_)) => {
                Self::Action(ColorAction::Preset(Preset::FIRST))
            }
            target => target,
        }
    }

    pub(crate) fn rect(self, picker: &ColorPickerPopup) -> Rect {
        let geometry = picker.geometry();
        let width = picker.request.logical_width as f32;
        let height = picker.popup_height() as f32;
        match self {
            Self::Channel(Channel::Saturation | Channel::Brightness) => {
                geometry.gradient_rect(width, height)
            }
            Self::Channel(Channel::Hue) => geometry.hue_rect(width, height),
            Self::Channel(Channel::Opacity) => geometry.alpha_rect(width, height),
            Self::Field(i) => geometry.input_rect(i, width, height),
            Self::Action(ColorAction::Sample) => geometry.eyedropper_rect(height),
            Self::Action(ColorAction::Copy) => geometry.preview_rect(height),
            Self::Action(ColorAction::Format) => geometry.mode_button_rect(width, height),
            Self::Action(ColorAction::Preset(i)) => geometry.swatch_rect(i.index(), width, height),
        }
    }

    pub(crate) fn at(picker: &ColorPickerPopup, point: Point) -> Option<Self> {
        let geometry = picker.geometry();
        let width = picker.request.logical_width as f32;
        let height = picker.popup_height() as f32;
        if let Some(target) = geometry.hit_drag_target(width, height, point) {
            return Some(Self::Channel(target));
        }
        if geometry.eyedropper_rect(height).contains(point) {
            return Some(Self::Action(ColorAction::Sample));
        }
        if geometry.hits_preview(height, point) {
            return Some(Self::Action(ColorAction::Copy));
        }
        if geometry
            .mode_button_rect(width, height)
            .contains_point_inclusive(point)
        {
            return Some(Self::Action(ColorAction::Format));
        }
        geometry
            .hit_input(width, height, point)
            .map(Self::Field)
            .or_else(|| {
                geometry
                    .hit_swatch(width, height, point)
                    .and_then(|i| geometry.palette.get(i))
                    .map(|preset| Self::Action(ColorAction::Preset(preset)))
            })
    }
}

/// Captions explain a field without participating in focus or activation. A
/// format change can replace a caption under a stationary pointer.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Hover {
    Control(Target),
    Caption { mode: ColorPickerMode, index: usize },
}

impl Hover {
    pub(crate) fn at(picker: &ColorPickerPopup, point: Point) -> Option<Self> {
        if let Some(target) = Target::at(picker, point) {
            return Some(Self::Control(target));
        }

        let width = picker.request.logical_width as f32;
        let geometry = picker.geometry();
        let index = geometry.hit_caption(width, geometry.popup_height() as f32, point)?;
        Some(Self::Caption {
            mode: picker.inputs.borrow().mode(),
            index,
        })
    }
}

/// Text focus belongs to the text controller, including when a native editor
/// releases a field. Pointer focus routes keys to the same control without
/// showing a keyboard outline until keyboard navigation or AT requests it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Focus {
    Text,
    Pointer(Target),
    Visible(Target),
}

impl ColorPickerPopup {
    pub(crate) fn focused_target(&self) -> Option<Target> {
        match self.focus {
            Focus::Text => self.inputs.borrow().focused().map(Target::Field),
            Focus::Pointer(target) | Focus::Visible(target) => Some(target),
        }
    }

    pub(crate) fn set_control_focus(&mut self, target: Option<Target>, visible: bool) -> bool {
        let focus = match target {
            None | Some(Target::Field(_)) => Focus::Text,
            Some(target) if visible => Focus::Visible(target),
            Some(target) => Focus::Pointer(target),
        };
        if self.focus == focus {
            return false;
        }
        if self.focused_target() == Some(Target::Action(ColorAction::Copy))
            && target != self.focused_target()
        {
            // An asynchronous paste cannot follow focus to a different control.
            self.swatch_editing.blur();
            if self.hovered_control() != Some(Target::Action(ColorAction::Copy)) {
                self.copied_color = None;
            }
        }
        self.focus = focus;
        true
    }

    pub(crate) fn focus(&mut self, target: Option<Target>, visible: bool) -> bool {
        let mut changed = self.set_control_focus(target, visible);
        let previous = self.inputs.borrow().focused();
        if let Some(old) = previous
            && target != Some(Target::Field(old))
        {
            changed |= self.clear_text_input_focus();
        }
        if let Some(Target::Field(index)) = target {
            changed |= self.inputs.borrow_mut().focus(index);
        }
        changed
    }

    pub(crate) fn enter_focus(&mut self, backwards: bool) -> bool {
        let mut stops = Target::tab_stops(self.inputs.borrow().count());
        let target = if backwards {
            stops.next_back()
        } else {
            stops.next()
        };
        self.focus(target, true)
    }

    /// At either boundary the widget yields focus to its parent. A standalone
    /// popup can then re-enter from the opposite end using the same stops.
    pub(crate) fn advance_focus(&mut self, backwards: bool) -> bool {
        let Some(current) = self.focused_target() else {
            return false;
        };
        let mut stops = Target::tab_stops(self.inputs.borrow().count());
        let stop = current.tab_stop();
        let next = if backwards {
            stops.rfind(|&target| target == stop);
            stops.next_back()
        } else {
            stops.find(|&target| target == stop);
            stops.next()
        };
        self.focus(next, true);
        if let Some(Target::Field(index)) = next {
            self.inputs.borrow_mut().select_all(index);
        }
        next.is_some()
    }

    pub(crate) fn tab(&mut self, backwards: bool) -> PopupUpdate {
        PopupUpdate::from(self.advance_focus(backwards) || self.enter_focus(backwards))
    }

    pub(crate) fn control_key(&mut self, key: Key<&str>) -> Option<PopupUpdate> {
        let target = self.focused_target()?;
        let key = match key {
            Key::Named(named) => named,
            Key::Character(" ") => NamedKey::Enter,
            _ => return None,
        };
        match target {
            Target::Field(_) => None,
            Target::Action(action) if key == NamedKey::Enter => Some(self.activate_action(action)),
            Target::Action(ColorAction::Preset(preset)) => {
                let i = preset.index();
                let palette = self.geometry().palette;
                let last = palette.count() - 1;
                let next = match key {
                    NamedKey::ArrowLeft => i.saturating_sub(1),
                    NamedKey::ArrowRight => (i + 1).min(last),
                    NamedKey::ArrowUp => i.saturating_sub(palette.columns()),
                    NamedKey::ArrowDown => (i + palette.columns()).min(last),
                    NamedKey::Home => 0,
                    NamedKey::End => last,
                    _ => return None,
                };
                Some(PopupUpdate::from(self.focus(
                    Some(Target::Action(ColorAction::Preset(palette.get(next)?))),
                    true,
                )))
            }
            Target::Channel(mut channel) => {
                if matches!(channel, Channel::Saturation | Channel::Brightness) {
                    channel = match key {
                        NamedKey::ArrowUp | NamedKey::ArrowDown => Channel::Brightness,
                        NamedKey::ArrowLeft | NamedKey::ArrowRight => Channel::Saturation,
                        _ => channel,
                    };
                }
                let next = match key {
                    NamedKey::ArrowUp | NamedKey::ArrowRight => channel.stepped(self.draft, 1.0),
                    NamedKey::ArrowDown | NamedKey::ArrowLeft => channel.stepped(self.draft, -1.0),
                    NamedKey::PageUp => channel.stepped(self.draft, 10.0),
                    NamedKey::PageDown => channel.stepped(self.draft, -10.0),
                    NamedKey::Home => 0.0,
                    NamedKey::End => channel.max(),
                    _ => return None,
                };
                let target = Target::Channel(channel);
                let focus_changed = self.focus(Some(target), true);
                let draft = channel.write(self.draft, next);
                let mut update = self.publish_draft(draft);
                update.redraw_popup |= focus_changed;
                Some(update)
            }
            _ => None,
        }
    }
}
