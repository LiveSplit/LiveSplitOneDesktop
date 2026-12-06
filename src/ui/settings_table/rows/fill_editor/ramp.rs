//! The gradient preview doubles as a two-stop selector. Markers sit at their
//! actual ends, and each half of the ramp is a generous hit target. Stop
//! positions are fixed by the layout format. The pointed color tabs sit in a
//! gutter aligned with the ramp endpoints, leaving the whole preview visible.

use crate::{
    localization::Label,
    ui::settings_table::{
        fills::gradient::{Axis, Fill, GradientControls},
        rows::fill_editor::{
            Command, FillEditor,
            fields::Stop,
            preview::{ALTERNATING_ROWS, Sample},
        },
        tr,
    },
};
use livesplit_core::Lang;
use livesplit_gui::{
    AccessibilityBuilder, FontContext, GuiResult,
    accessibility::{is_accessible_rect, rect_to_accesskit},
    accesskit::{Action, ActionRequest, Node, NodeId, Role},
    drawing::draw_control_outline,
    graphics::{
        Canvas, Paint, Path, PathBuilder, Point, Rect,
        paint::{Join, Style},
    },
    input::{CursorIcon, ElementState, Key, MouseButton, NamedKey},
    theme::Appearance,
    widgets::{Event, Measure, Update, Widget},
};
use std::{cell::Cell, rc::Rc};

pub struct Ramp {
    sample: Sample,
    colors: GradientControls,
    selected: Rc<Cell<Stop>>,
    lang: Lang,
    appearance: Appearance,
    bounds: Rect,
    focused: bool,
    focus_visible: bool,
    hovered: bool,
    tabs: [Path; 2],
}

impl Ramp {
    pub fn new(
        editor: &FillEditor,
        selected: Rc<Cell<Stop>>,
        appearance: Appearance,
        lang: Lang,
        height: f32,
    ) -> Self {
        Self {
            sample: Sample::new(editor, appearance, height),
            colors: editor.colors.clone(),
            selected,
            lang,
            appearance,
            bounds: Rect::new_empty(),
            focused: false,
            focus_visible: false,
            hovered: false,
            tabs: [stop_tab(false), stop_tab(true)],
        }
    }

    fn half(&self, end: bool) -> Rect {
        let bounds = self.bounds;
        match self.colors.kind() {
            Fill::Alternating => {
                // The first occurrence of the corresponding stripe contains
                // its marker and is also its accessible click target.
                let preview = self.preview_rect();
                let stripe_height = preview.height() / ALTERNATING_ROWS as f32;
                Rect::from_xywh(
                    bounds.left,
                    preview.top + if end { stripe_height } else { 0.0 },
                    bounds.width(),
                    stripe_height,
                )
            }
            Fill::Gradient(Axis::Vertical) => {
                let middle = bounds.center_y();
                if end {
                    Rect::new(bounds.left, middle, bounds.right, bounds.bottom)
                } else {
                    Rect::new(bounds.left, bounds.top, bounds.right, middle)
                }
            }
            _ => {
                let middle = bounds.center_x();
                if end {
                    Rect::new(middle, bounds.top, bounds.right, bounds.bottom)
                } else {
                    Rect::new(bounds.left, bounds.top, middle, bounds.bottom)
                }
            }
        }
    }

    fn stop_at(&self, position: Point) -> Stop {
        if self.colors.kind() == Fill::Alternating {
            let preview = self.preview_rect();
            let row = ((position.y - preview.top) / preview.height() * ALTERNATING_ROWS as f32)
                .floor()
                .clamp(0.0, (ALTERNATING_ROWS - 1) as f32) as usize;
            if row.is_multiple_of(2) {
                Stop::Start
            } else {
                Stop::End
            }
        } else if self.half(true).contains(position) {
            Stop::End
        } else {
            Stop::Start
        }
    }

    fn side_tabs(&self) -> bool {
        matches!(
            self.colors.kind(),
            Fill::Gradient(Axis::Vertical) | Fill::Alternating
        )
    }

    fn preview_rect(&self) -> Rect {
        let mut rect = self.bounds;
        if self.side_tabs() {
            rect.right -= TAB_DEPTH + OUTLINE;
            if self.colors.kind() != Fill::Alternating {
                rect.top += TAB_HALF_WIDTH + OUTLINE;
                rect.bottom -= TAB_HALF_WIDTH + OUTLINE;
            }
        } else {
            rect.bottom -= TAB_DEPTH + OUTLINE;
            rect.left += TAB_HALF_WIDTH + OUTLINE;
            rect.right -= TAB_HALF_WIDTH + OUTLINE;
        }
        rect
    }

    fn marker(&self, end: bool) -> Point {
        let rect = self.preview_rect();
        match self.colors.kind() {
            Fill::Alternating => Point::new(
                rect.right,
                rect.top + rect.height() / ALTERNATING_ROWS as f32 * if end { 1.5 } else { 0.5 },
            ),
            Fill::Gradient(Axis::Vertical) => {
                Point::new(rect.right, if end { rect.bottom } else { rect.top })
            }
            _ => Point::new(if end { rect.right } else { rect.left }, rect.bottom),
        }
    }

    fn focus(&mut self, focused: bool, visible: bool) -> bool {
        let changed = (self.focused, self.focus_visible) != (focused, visible);
        self.focused = focused;
        self.focus_visible = visible;
        changed
    }
}

// Logical pixels. The pointed tip meets the authored endpoint, with the
// color chip in the gutter so it never hides the gradient itself.
const TAB_HALF_WIDTH: f32 = 6.0;
const TAB_DEPTH: f32 = 13.0;
const OUTLINE: f32 = 2.0;

fn stop_tab(side: bool) -> Path {
    let point = |x, y| {
        if side {
            Point::new(y, x)
        } else {
            Point::new(x, y)
        }
    };
    let mut path = PathBuilder::new();
    path.move_to(point(0.0, 0.0))
        .line_to(point(TAB_HALF_WIDTH, 5.0))
        .line_to(point(TAB_HALF_WIDTH, TAB_DEPTH))
        .line_to(point(-TAB_HALF_WIDTH, TAB_DEPTH))
        .line_to(point(-TAB_HALF_WIDTH, 5.0))
        .close();
    path.detach()
}

impl Widget<Command> for Ramp {
    fn measure(&mut self, fonts: &FontContext, width: f32) -> GuiResult<Measure> {
        Widget::<Command>::measure(&mut self.sample, fonts, width)
    }

    fn layout(&mut self, fonts: &FontContext, bounds: Rect) -> GuiResult<()> {
        self.bounds = bounds;
        Widget::<Command>::layout(&mut self.sample, fonts, self.bounds)
    }

    fn draw(&mut self, canvas: &Canvas, fonts: &FontContext, caret: bool) -> GuiResult<()> {
        // The axis can change between layout passes. The selected axis owns
        // the preview gutter as well as pointer and accessibility geometry.
        let rect = self.preview_rect();
        self.sample.fill_bounds(rect);
        Widget::<Command>::draw(&mut self.sample, canvas, fonts, caret)?;
        let mut paint = Paint::default();
        paint.set_anti_alias(true);
        paint.set_stroke_join(Join::Round);
        let tab = &self.tabs[usize::from(self.side_tabs())];
        for (stop, color) in [
            (Stop::Start, self.colors.primary.get()),
            (Stop::End, self.colors.secondary.get()),
        ] {
            let saved = canvas.save();
            canvas.translate(self.marker(stop == Stop::End));
            paint.set_style(Style::Stroke);
            let selected = self.selected.get() == stop;
            paint.set_stroke_width(if selected { 3.0 } else { 1.0 });
            paint.set_color(if selected {
                self.appearance.text_color()
            } else {
                self.appearance.muted_text_color()
            });
            canvas.draw_path(tab, &paint);
            paint.set_style(Style::Fill);
            paint.set_color(color.with_alpha(1.0).to_color());
            canvas.draw_path(tab, &paint);
            canvas.restore_to_count(saved);
        }
        if self.focus_visible {
            draw_control_outline(
                canvas,
                self.bounds.with_outset((2.0, 2.0)),
                3.0,
                1.0,
                self.appearance.focus_border_color(),
            );
        }
        Ok(())
    }

    fn handle_event(&mut self, event: Event<'_>) -> Update<Command> {
        let changed = match event {
            Event::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                position: Some(position),
                ..
            } if self.bounds.contains(position) => {
                let stop = self.stop_at(position);
                let changed = self.selected.replace(stop) != stop;
                self.focus(true, false) || changed
            }
            Event::KeyboardInput(key) if self.focused && key.state == ElementState::Pressed => {
                let stop = match key.logical_key.as_ref() {
                    Key::Named(NamedKey::ArrowLeft | NamedKey::ArrowUp | NamedKey::Home) => {
                        Stop::Start
                    }
                    Key::Named(NamedKey::ArrowRight | NamedKey::ArrowDown | NamedKey::End) => {
                        Stop::End
                    }
                    _ => return Update::none(),
                };
                return Update::redraw_if(self.selected.replace(stop) != stop).handled_key();
            }
            Event::Focused(true) => self.focus(true, true),
            Event::Focused(false) | Event::WindowFocused(false) => self.focus(false, false),
            Event::CursorMoved { position, .. } | Event::PointerPosition { position } => {
                self.hovered = self.bounds.contains(position);
                false
            }
            Event::CursorLeft => {
                self.hovered = false;
                false
            }
            _ => false,
        };
        Update::redraw_if(changed)
    }

    fn append_accessibility(
        &self,
        builder: &mut AccessibilityBuilder,
        path: &mut Vec<usize>,
        nodes: &mut Vec<NodeId>,
    ) {
        if !is_accessible_rect(self.bounds) {
            return;
        }
        let mut stops = Vec::with_capacity(2);
        for (i, (stop, label, color)) in [
            (Stop::Start, Label::StartColor, self.colors.primary.get()),
            (Stop::End, Label::EndColor, self.colors.secondary.get()),
        ]
        .into_iter()
        .enumerate()
        {
            let mut node = Node::new(Role::RadioButton);
            node.set_label(tr(label, self.lang));
            node.set_value(color.to_string());
            node.set_bounds(rect_to_accesskit(self.half(i == 1)));
            node.set_toggled((self.selected.get() == stop).into());
            node.add_action(Action::Click);
            node.add_action(Action::Focus);
            path.push(i);
            let id = builder.push_node(path, node, Vec::new());
            path.pop();
            if self.focused && self.selected.get() == stop {
                builder.set_focus(id);
            }
            stops.push(id);
        }

        // Both endpoints share one keyboard stop. Keep their existing action
        // paths while associating the two choices with their painted ramp.
        let mut group = Node::new(Role::RadioGroup);
        group.set_label(tr(self.colors.kind().label(), self.lang));
        group.set_bounds(rect_to_accesskit(self.bounds));
        nodes.push(builder.push_node(path, group, stops));
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> Update<Command> {
        let stop = match path {
            [0] => Stop::Start,
            [1] => Stop::End,
            _ => return Update::none(),
        };
        match request.action {
            Action::Click | Action::Focus => {
                let changed = self.selected.replace(stop) != stop;
                Update::redraw_if(self.focus(true, true) || changed)
            }
            Action::Blur => Update::redraw_if(self.focus(false, false)),
            _ => Update::none(),
        }
    }

    fn focus_first(&mut self) -> bool {
        self.focus(true, true)
    }

    fn clear_focus(&mut self) -> bool {
        self.focus(false, false)
    }

    fn has_focus(&self) -> bool {
        self.focused
    }

    fn focused_rect(&self) -> Option<Rect> {
        self.focused.then_some(self.bounds)
    }

    fn cursor_icon(&self) -> CursorIcon {
        if self.hovered {
            CursorIcon::Pointer
        } else {
            CursorIcon::Default
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::ui::settings_table::{
        fills::gradient::{Axis, Family, Fill, GradientControls},
        rows::fill_editor::{FillEditor, fields::Stop, ramp::Ramp},
    };
    use livesplit_core::{Lang, settings::Gradient as SettingsGradient};
    use livesplit_gui::{
        graphics::{Point, Rect},
        input::{ElementState, Key, KeyEvent, KeyLocation, NamedKey, PhysicalKey},
        theme::Appearance,
        widgets::{Event, Widget},
    };
    use std::{cell::Cell, rc::Rc};

    #[test]
    fn stop_hit_targets_follow_the_painted_axis_and_keyboard_selection() {
        let colors = GradientControls::from_gradient(Family::List, SettingsGradient::Transparent);
        let selected = Rc::new(Cell::new(Stop::Start));
        let mut ramp = Ramp::new(
            &FillEditor::colors(&colors),
            selected.clone(),
            Appearance::Light,
            Lang::English,
            52.0,
        );
        ramp.bounds = Rect::from_xywh(10.0, 10.0, 300.0, 52.0);
        for kind in [
            Fill::Gradient(Axis::Horizontal),
            Fill::Gradient(Axis::Vertical),
            Fill::Alternating,
        ] {
            colors.select(kind);
            assert_eq!(ramp.stop_at(ramp.marker(false)), Stop::Start);
            assert_eq!(ramp.stop_at(ramp.marker(true)), Stop::End);
            assert_eq!(ramp.stop_at(Point::new(290.0, 59.0)), Stop::End);
        }

        ramp.focus_first();
        for (named, expected) in [(NamedKey::End, Stop::End), (NamedKey::ArrowUp, Stop::Start)] {
            ramp.handle_event(Event::KeyboardInput(&KeyEvent {
                physical_key: PhysicalKey::Unidentified,
                logical_key: Key::Named(named),
                key_without_modifiers: Key::Named(named),
                location: KeyLocation::Standard,
                state: ElementState::Pressed,
                repeat: false,
                text: None,
                text_with_all_modifiers: None,
            }));
            assert_eq!(selected.get(), expected);
        }
    }
}
