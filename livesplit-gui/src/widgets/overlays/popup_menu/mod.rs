//! Menu model, action selection and popup request construction.
//!
//! The popup runtime handles menu content; the runner owns native windows/focus.
//! Callers keep shared model and owner windows on the UI thread. Requests carry
//! no native ownership; the popup manager resolves it from the opener's window.

use crate::{
    Window, diagnostics,
    graphics::{Point, Rect},
    host::window::anchor::PopupAnchor,
    interaction::bindings,
    widgets::{
        ButtonData, Event, IconDefinition, OverlayProducer,
        overlays::{popup_menu::geometry::menu_height_limit, source::PopupSourceId},
    },
};
use dpi::PhysicalPosition;
use std::{borrow::Cow, cell::RefCell, ptr, rc::Rc};

mod action_map;
pub(crate) mod geometry;
pub use action_map::PopupMenuActionMap;

#[derive(Clone, Copy)]
pub struct PopupMenuButton {
    pub id: usize,
    pub icon: &'static IconDefinition,
    pub enabled: bool,
    pub label: &'static str,
    pub tooltip: Option<&'static str>,
    pub icon_stroke_width: Option<f32>,
}

impl PopupMenuButton {
    /// Labels and help are supplied by the opener, including localization. An
    /// icon is presentation only; it must not be the action's only explanation.
    pub const fn action(
        id: usize,
        icon: &'static IconDefinition,
        label: &'static str,
        tooltip: &'static str,
    ) -> Self {
        Self {
            id,
            icon,
            enabled: true,
            label,
            tooltip: Some(tooltip),
            icon_stroke_width: None,
        }
    }

    pub const fn disabled_action(
        id: usize,
        icon: &'static IconDefinition,
        label: &'static str,
        tooltip: &'static str,
    ) -> Self {
        Self {
            enabled: false,
            ..Self::action(id, icon, label, tooltip)
        }
    }

    pub const fn with_tooltip(mut self, tooltip: &'static str) -> Self {
        self.tooltip = Some(tooltip);
        self
    }

    pub const fn with_icon_stroke_width(mut self, stroke_width: f32) -> Self {
        self.icon_stroke_width = Some(stroke_width);
        self
    }
}

impl ButtonData for PopupMenuButton {
    fn label(&self) -> &str {
        self.label
    }
}

#[derive(Clone)]
pub enum PopupMenuEntry {
    Action {
        id: usize,
        label: String,
        enabled: bool,
        active: bool,
        dirty: bool,
        icon: Option<&'static IconDefinition>,
        tooltip: Option<Cow<'static, str>>,
    },
    Submenu {
        label: String,
        entries: Vec<PopupMenuEntry>,
        enabled: bool,
        active: bool,
        dirty: bool,
        icon: Option<&'static IconDefinition>,
        tooltip: Option<Cow<'static, str>>,
    },
    Header {
        label: String,
    },
    Toggle {
        left_id: usize,
        left_label: String,
        right_id: usize,
        right_label: String,
        /// The half whose value is currently in effect.
        selected: MenuToggleSide,
    },
    ButtonGrid {
        columns: usize,
        buttons: Vec<PopupMenuButton>,
    },
    Separator,
}

/// One half of a [`PopupMenuEntry::Toggle`] row: the left or the right of
/// its two mutually exclusive values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuToggleSide {
    Left,
    Right,
}

impl PartialEq for PopupMenuEntry {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (
                Self::Action {
                    id: left_id,
                    label: left_label,
                    enabled: left_enabled,
                    active: left_active,
                    dirty: left_dirty,
                    icon: left_icon,
                    tooltip: left_tooltip,
                },
                Self::Action {
                    id: right_id,
                    label: right_label,
                    enabled: right_enabled,
                    active: right_active,
                    dirty: right_dirty,
                    icon: right_icon,
                    tooltip: right_tooltip,
                },
            ) => {
                left_id == right_id
                    && left_label == right_label
                    && left_enabled == right_enabled
                    && left_active == right_active
                    && left_dirty == right_dirty
                    && same_icon(*left_icon, *right_icon)
                    && left_tooltip == right_tooltip
            }
            (Self::Header { label: left_label }, Self::Header { label: right_label }) => {
                left_label == right_label
            }
            (
                Self::Toggle {
                    left_id: left_left_id,
                    left_label: left_left_label,
                    right_id: left_right_id,
                    right_label: left_right_label,
                    selected: left_selected,
                },
                Self::Toggle {
                    left_id: right_left_id,
                    left_label: right_left_label,
                    right_id: right_right_id,
                    right_label: right_right_label,
                    selected: right_selected,
                },
            ) => {
                left_left_id == right_left_id
                    && left_left_label == right_left_label
                    && left_right_id == right_right_id
                    && left_right_label == right_right_label
                    && left_selected == right_selected
            }
            (
                Self::ButtonGrid {
                    columns: left_columns,
                    buttons: left,
                },
                Self::ButtonGrid {
                    columns: right_columns,
                    buttons: right,
                },
            ) => {
                left_columns == right_columns
                    && left.len() == right.len()
                    && left.iter().zip(right.iter()).all(|(left, right)| {
                        left.id == right.id
                            && left.label == right.label
                            && left.enabled == right.enabled
                            && left.tooltip == right.tooltip
                            && left.icon_stroke_width == right.icon_stroke_width
                            && ptr::eq(left.icon, right.icon)
                    })
            }
            (
                Self::Submenu {
                    label: left_label,
                    entries: left_entries,
                    enabled: left_enabled,
                    active: left_active,
                    dirty: left_dirty,
                    icon: left_icon,
                    tooltip: left_tooltip,
                },
                Self::Submenu {
                    label: right_label,
                    entries: right_entries,
                    enabled: right_enabled,
                    active: right_active,
                    dirty: right_dirty,
                    icon: right_icon,
                    tooltip: right_tooltip,
                },
            ) => {
                left_label == right_label
                    && left_entries == right_entries
                    && left_enabled == right_enabled
                    && left_active == right_active
                    && left_dirty == right_dirty
                    && same_icon(*left_icon, *right_icon)
                    && left_tooltip == right_tooltip
            }
            (Self::Separator, Self::Separator) => true,
            _ => false,
        }
    }
}

impl Eq for PopupMenuEntry {}

fn same_icon(
    left: Option<&'static IconDefinition>,
    right: Option<&'static IconDefinition>,
) -> bool {
    match (left, right) {
        (Some(left), Some(right)) => ptr::eq(left, right),
        (None, None) => true,
        _ => false,
    }
}

impl PopupMenuEntry {
    pub fn action(id: usize, label: impl Into<String>) -> Self {
        Self::Action {
            id,
            label: label.into(),
            enabled: true,
            active: false,
            dirty: false,
            icon: None,
            tooltip: None,
        }
    }

    pub fn disabled_action(id: usize, label: impl Into<String>) -> Self {
        Self::Action {
            id,
            label: label.into(),
            enabled: false,
            active: false,
            dirty: false,
            icon: None,
            tooltip: None,
        }
    }

    pub fn submenu(
        label: impl Into<String>,
        entries: impl IntoIterator<Item = PopupMenuEntry>,
    ) -> Self {
        Self::Submenu {
            label: label.into(),
            entries: entries.into_iter().collect(),
            enabled: true,
            active: false,
            dirty: false,
            icon: None,
            tooltip: None,
        }
    }

    pub fn disabled_submenu(
        label: impl Into<String>,
        entries: impl IntoIterator<Item = PopupMenuEntry>,
    ) -> Self {
        Self::Submenu {
            label: label.into(),
            entries: entries.into_iter().collect(),
            enabled: false,
            active: false,
            dirty: false,
            icon: None,
            tooltip: None,
        }
    }

    pub fn header(label: impl Into<String>) -> Self {
        Self::Header {
            label: label.into(),
        }
    }

    pub fn toggle(
        left_id: usize,
        left_label: impl Into<String>,
        right_id: usize,
        right_label: impl Into<String>,
        selected: MenuToggleSide,
    ) -> Self {
        Self::Toggle {
            left_id,
            left_label: left_label.into(),
            right_id,
            right_label: right_label.into(),
            selected,
        }
    }

    pub fn button_row(buttons: impl IntoIterator<Item = PopupMenuButton>) -> Self {
        let buttons = buttons.into_iter().collect::<Vec<_>>();
        Self::ButtonGrid {
            columns: buttons.len().max(1),
            buttons,
        }
    }

    pub fn button_grid(columns: usize, buttons: impl IntoIterator<Item = PopupMenuButton>) -> Self {
        Self::ButtonGrid {
            columns: columns.max(1),
            buttons: buttons.into_iter().collect(),
        }
    }

    pub fn with_active(mut self, active: bool) -> Self {
        if let Self::Action { active: value, .. } | Self::Submenu { active: value, .. } = &mut self
        {
            *value = active;
        }
        self
    }

    pub fn with_icon(mut self, icon: &'static IconDefinition) -> Self {
        if let Self::Action { icon: value, .. } | Self::Submenu { icon: value, .. } = &mut self {
            *value = Some(icon);
        }
        self
    }

    pub(crate) fn icon(&self) -> Option<&'static IconDefinition> {
        match self {
            Self::Action { icon, .. } | Self::Submenu { icon, .. } => *icon,
            Self::Header { .. }
            | Self::Toggle { .. }
            | Self::ButtonGrid { .. }
            | Self::Separator => None,
        }
    }

    /// Explanatory help for a menu row. Translations can be borrowed for
    /// the menu's lifetime; caller-formatted descriptions belong to the row.
    pub fn with_tooltip(mut self, text: impl Into<Cow<'static, str>>) -> Self {
        if let Self::Action { tooltip, .. } | Self::Submenu { tooltip, .. } = &mut self {
            *tooltip = Some(text.into());
        }
        self
    }

    /// The help attached to this row. Composite rows supply their own
    /// descriptions for individual controls.
    pub fn tooltip(&self) -> Option<&str> {
        match self {
            Self::Action { tooltip, .. } | Self::Submenu { tooltip, .. } => {
                tooltip.as_deref().filter(|text| !text.is_empty())
            }
            _ => None,
        }
    }

    pub const fn separator() -> Self {
        Self::Separator
    }

    pub fn with_dirty(mut self, dirty: bool) -> Self {
        if let Self::Action { dirty: value, .. } | Self::Submenu { dirty: value, .. } = &mut self {
            *value = dirty;
        }
        self
    }

    pub(crate) const fn dirty(&self) -> bool {
        match self {
            Self::Action { dirty, .. } | Self::Submenu { dirty, .. } => *dirty,
            Self::Header { .. }
            | Self::Toggle { .. }
            | Self::ButtonGrid { .. }
            | Self::Separator => false,
        }
    }
}

#[derive(Clone)]
struct PopupMenuState {
    entries: Vec<PopupMenuEntry>,
}

pub struct PopupMenuHandle(Rc<RefCell<PopupMenuState>>);

impl Clone for PopupMenuHandle {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl PopupMenuHandle {
    pub fn new<I>(entries: I) -> Self
    where
        I: IntoIterator<Item = PopupMenuEntry>,
    {
        Self(Rc::new(RefCell::new(PopupMenuState {
            entries: entries.into_iter().collect(),
        })))
    }

    pub fn entries(&self) -> Vec<PopupMenuEntry> {
        self.0.borrow().entries.clone()
    }

    pub fn set_entries<I>(&self, entries: I) -> bool
    where
        I: IntoIterator<Item = PopupMenuEntry>,
    {
        let mut state = self.0.borrow_mut();
        let entries = entries.into_iter().collect::<Vec<_>>();

        if state.entries == entries {
            return false;
        }

        state.entries = entries;
        true
    }

    /// Open at the invocation point in the owner's logical coordinates.
    /// Keyboard and assistive invocations highlight the first enabled item.
    pub(crate) fn open_overlay_context_menu(
        &self,
        window: &Window,
        source_id: PopupSourceId,
        trigger: ContextMenuTrigger,
        logical_width: f64,
        popups: &OverlayProducer,
    ) -> bool {
        let (point, selection) = trigger.placement();
        self.open(
            window,
            source_id,
            PopupAnchor::Point(point),
            logical_width,
            selection,
            popups,
        )
    }

    /// A field's suggestions open against its bounds for both input methods.
    pub(crate) fn open_below(
        &self,
        window: &Window,
        source_id: PopupSourceId,
        bounds: Rect,
        logical_width: f64,
        keyboard: bool,
        popups: &OverlayProducer,
    ) -> bool {
        let selection = if keyboard {
            PopupMenuInitialSelection::FirstSelectable
        } else {
            PopupMenuInitialSelection::None
        };
        self.open(
            window,
            source_id,
            PopupAnchor::BelowStart(bounds),
            logical_width,
            selection,
            popups,
        )
    }

    fn open(
        &self,
        window: &Window,
        source_id: PopupSourceId,
        anchor: PopupAnchor,
        logical_width: f64,
        initial_selection: PopupMenuInitialSelection,
        popups: &OverlayProducer,
    ) -> bool {
        let scale = window.scale_factor();
        let request = PopupMenuPopupRequest {
            entries: self.entries(),
            anchor,
            screen_position: anchor.screen_position(window.surface_screen_position(), scale),
            logical_width,
            max_logical_height: window
                .popup_area()
                .map(|(_, size)| menu_height_limit(size.height, scale)),
            initial_selection,
        };

        if let Err(error) = popups.request_menu_open(source_id, window.id(), request) {
            diagnostics::report(format_args!("Failed to request popup menu: {error}"));
            return false;
        }
        true
    }
}

/// The logical point where a context menu was invoked. Both input methods use
/// the same native point placement, including at screen edges. Retaining the
/// input method lets keyboard users act on the first enabled item immediately.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ContextMenuTrigger {
    /// The position reported by the mouse event.
    Pointer(Point),
    /// The center of the focused control, or the caret when working with text.
    /// Assistive actions use the same position and initial selection as keys.
    Focus(Point),
}

impl ContextMenuTrigger {
    /// A pointer targets the hit region. Keyboard invocation follows focus even
    /// after the pointer has left the control.
    pub(crate) fn from_event<'a>(
        event: &Event<'a>,
        hit: impl FnOnce(Point) -> bool,
        focus: impl FnOnce() -> Option<Rect>,
    ) -> Option<(&'a Window, ContextMenuTrigger)> {
        match event {
            Event::MouseInput {
                window,
                state,
                button,
                position: Some(p),
                ..
            } if bindings::context_menu_mouse_requested(*state, *button) && hit(*p) => {
                Some((*window, ContextMenuTrigger::Pointer(*p)))
            }
            Event::ContextMenu { window } => {
                focus().map(|r| (*window, ContextMenuTrigger::Focus(r.center())))
            }
            _ => None,
        }
    }

    pub(crate) fn placement(self) -> (Point, PopupMenuInitialSelection) {
        match self {
            Self::Pointer(point) => (point, PopupMenuInitialSelection::None),
            Self::Focus(point) => (point, PopupMenuInitialSelection::FirstSelectable),
        }
    }
}

/// Selection to establish before the menu's first paint. Pointer opening leaves
/// rows unhighlighted; keyboard entry chooses the first enabled target without
/// activating it or opening another descendant.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum PopupMenuInitialSelection {
    None,
    FirstSelectable,
}

#[derive(Clone)]
pub(crate) struct PopupMenuPopupRequest {
    pub entries: Vec<PopupMenuEntry>,
    pub screen_position: PhysicalPosition<i32>,
    pub logical_width: f64,
    /// The tallest the menu may be, from the monitor it opens on (see
    /// `popup_runtime::menu_height_limit`); a menu with more entries
    /// scrolls. None while the monitor is unknown.
    pub max_logical_height: Option<f64>,

    /// Geometry in the opening window, retained through native placement.
    pub anchor: PopupAnchor,
    pub initial_selection: PopupMenuInitialSelection,
}

impl PopupMenuPopupRequest {
    /// Only a child opened beside a parent row participates in submenu focus
    /// and Left-arrow dismissal. The row is required to construct this case.
    pub(crate) fn is_submenu(&self) -> bool {
        matches!(self.anchor, PopupAnchor::Beside(_))
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        graphics::Point,
        widgets::{ContextMenuTrigger, PopupMenuInitialSelection},
    };

    #[test]
    fn keyboard_and_pointer_at_the_same_point_differ_only_in_initial_selection() {
        let point = Point::new(110.5, 94.25);
        assert_eq!(
            ContextMenuTrigger::Pointer(point).placement(),
            (point, PopupMenuInitialSelection::None)
        );
        assert_eq!(
            ContextMenuTrigger::Focus(point).placement(),
            (point, PopupMenuInitialSelection::FirstSelectable)
        );
    }
}
