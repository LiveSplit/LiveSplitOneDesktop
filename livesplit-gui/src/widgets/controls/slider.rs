//! Horizontal percentage adjustment with a read-only value and one focus stop.
//! The UI-thread handle owns the exact normalized value. Pointer, keyboard and
//! assistive edits choose whole percentages. Callers supply all labels and
//! style; real motion alone advances a drag, never paint-time hit testing.

pub use crate::appearance::styles::SliderStyle;
use crate::{
    AccessibilityBuilder, FontContext, GuiResult,
    accessibility::{is_accessible_rect, rect_to_accesskit},
    appearance::styles::SurfaceStyle,
    graphics::{
        Canvas, Paint, Point, Rect,
        drawing::{
            draw_control_outline,
            slider::{draw_slider_knob, slider_value_to_x, slider_x_to_value},
        },
        text::{LayoutFonts, Paragraph},
    },
    interaction::events::{CursorIcon, ElementState, Key, MouseButton, NamedKey},
    widgets::{Event, Measure, Update, Widget, content::typography::numeric_readout},
};
use accesskit::{Action, ActionData, ActionRequest, Node, NodeId, Orientation, Role};
use std::{cell::Cell, rc::Rc};

const FULL: f32 = 100.0;
/// A larger keyboard step for quickly crossing the track.
const PAGE: i16 = 10;
// Logical points. Keep a full pointer target around the narrow rail and reserve
// a stable trailing column for three digits and a localized percent suffix.
const HEIGHT: f32 = 30.0;
const READOUT_WIDTH: f32 = 48.0;
const GAP: f32 = 6.0;
const RAIL_HEIGHT: f32 = 4.0;

/// Shared normalized percentage. Initial fractional percentages from saved
/// layouts retain their precision until the user changes that particular field.
#[derive(Clone)]
pub struct PercentageHandle(Rc<Cell<f32>>);

impl PercentageHandle {
    pub fn new(fraction: f32) -> Self {
        Self(Rc::new(Cell::new(if fraction.is_nan() {
            0.0
        } else {
            fraction.clamp(0.0, 1.0)
        })))
    }

    pub fn fraction(&self) -> f32 {
        self.0.get()
    }

    fn percent(&self) -> u8 {
        (self.fraction() * FULL).round() as u8
    }

    fn step(&self, delta: i16) -> bool {
        self.set_percent(i16::from(self.percent()) + delta)
    }

    fn set_percent(&self, percent: i16) -> bool {
        let next = f32::from(percent.clamp(0, 100)) / FULL;
        self.0.replace(next) != next
    }
}

struct Readout {
    fonts: LayoutFonts,
    percent: u8,
    paragraph: Paragraph,
}

pub struct PercentageSlider {
    value: PercentageHandle,
    label: String,
    suffix: &'static str,
    style: SurfaceStyle<SliderStyle>,
    bounds: Rect,
    hovered: bool,
    dragging: bool,
    focused: bool,
    focus_visible: bool,
    readout: Option<Readout>,
}

impl PercentageSlider {
    pub fn new(
        value: PercentageHandle,
        label: &str,
        suffix: &'static str,
        style: impl Into<SurfaceStyle<SliderStyle>>,
    ) -> Self {
        Self {
            value,
            label: label.into(),
            suffix,
            style: style.into(),
            bounds: Rect::new_empty(),
            hovered: false,
            dragging: false,
            focused: false,
            focus_visible: false,
            readout: None,
        }
    }

    fn track(&self) -> Rect {
        Rect::from_xywh(
            self.bounds.left,
            self.bounds.top,
            (self.bounds.width() - READOUT_WIDTH - GAP).max(0.0),
            self.bounds.height(),
        )
    }

    fn choose_x(&self, x: f32) -> bool {
        self.value
            .set_percent((slider_x_to_value(self.track(), x) * FULL).round() as i16)
    }

    fn mouse_button(&mut self, state: ElementState, point: Option<Point>) -> bool {
        match state {
            ElementState::Pressed => {
                let Some(point) = point.filter(|p| self.track().contains(*p)) else {
                    return false;
                };
                self.dragging = true;
                self.focused = true;
                self.focus_visible = false;
                self.choose_x(point.x);
                true
            }
            ElementState::Released if self.dragging => {
                // Use the release coordinate even if the platform coalesced
                // the last motion event, including a release beyond the ends.
                if let Some(point) = point {
                    self.choose_x(point.x);
                }
                self.dragging = false;
                true
            }
            ElementState::Released => false,
        }
    }

    fn pointer_moved(&mut self, position: Point) -> bool {
        if self.dragging {
            self.choose_x(position.x)
        } else {
            self.hover(position)
        }
    }

    fn hover(&mut self, position: Point) -> bool {
        let hover = self.track().contains(position);
        std::mem::replace(&mut self.hovered, hover) != hover
    }

    fn adjust(&self, key: &Key) -> Option<bool> {
        Some(match key {
            Key::Named(NamedKey::ArrowLeft | NamedKey::ArrowDown) => self.value.step(-1),
            Key::Named(NamedKey::ArrowRight | NamedKey::ArrowUp) => self.value.step(1),
            Key::Named(NamedKey::PageDown) => self.value.step(-PAGE),
            Key::Named(NamedKey::PageUp) => self.value.step(PAGE),
            Key::Named(NamedKey::Home) => self.value.set_percent(0),
            Key::Named(NamedKey::End) => self.value.set_percent(100),
            _ => return None,
        })
    }

    fn focus(&mut self, focused: bool) -> bool {
        let changed = self.focused != focused || self.focus_visible != focused || self.dragging;
        self.focused = focused;
        self.focus_visible = focused;
        self.dragging = false;
        changed
    }
}

impl<M> Widget<M> for PercentageSlider {
    fn handle_event(&mut self, event: Event<'_>) -> Update<M> {
        let changed = match event {
            Event::MouseInput {
                state,
                button: MouseButton::Left,
                position,
                ..
            } => self.mouse_button(state, position),
            Event::CursorMoved { position, .. } => self.pointer_moved(position),
            Event::PointerPosition { position } => self.hover(position),
            Event::CursorLeft => std::mem::take(&mut self.hovered),
            Event::Focused(false) => self.focus(false),
            Event::WindowFocused(false) => std::mem::take(&mut self.dragging),
            Event::KeyboardInput(key) if self.focused && key.state == ElementState::Pressed => {
                return match self.adjust(&key.logical_key) {
                    Some(changed) => Update::redraw_if(changed).handled_key(),
                    None => Update::none(),
                };
            }
            _ => false,
        };
        Update::redraw_if(changed)
    }

    fn measure(&mut self, _: &FontContext, width: f32) -> GuiResult<Measure> {
        Ok(Measure {
            width,
            height: HEIGHT,
        })
    }

    fn layout(&mut self, _: &FontContext, rect: Rect) -> GuiResult<()> {
        self.bounds = rect;
        Ok(())
    }

    fn draw(&mut self, canvas: &Canvas, fonts: &FontContext, _: bool) -> GuiResult<()> {
        let track = self.track();
        let x = slider_value_to_x(track, self.value.fraction());
        let left = slider_value_to_x(track, 0.0);
        let right = slider_value_to_x(track, 1.0);
        let top = track.center_y() - RAIL_HEIGHT * 0.5;
        let mut paint = Paint::default();
        paint.set_anti_alias(true);
        for (end, color) in [(right, self.style.track), (x, self.style.filled)] {
            paint.set_color(color);
            canvas.draw_round_rect(
                Rect::from_xywh(left, top, end - left, RAIL_HEIGHT),
                RAIL_HEIGHT * 0.5,
                RAIL_HEIGHT * 0.5,
                &paint,
            );
        }
        let center = Point::new(x, track.center_y());
        draw_slider_knob(
            canvas,
            center,
            self.style.thumb,
            if self.hovered || self.dragging {
                self.style.filled
            } else {
                self.style.border
            },
        );
        if self.focus_visible {
            draw_control_outline(
                canvas,
                track,
                RAIL_HEIGHT,
                crate::appearance::theme::FOCUS_BORDER_WIDTH,
                self.style.focus,
            );
        }
        let percent = self.value.percent();
        // A drag requantizes often. Shape only at a new displayed value and
        // reuse that paragraph for hover, focus and unchanged paints.
        if self
            .readout
            .as_ref()
            .is_none_or(|cached| cached.percent != percent || !cached.fonts.matches(fonts))
        {
            self.readout = Some(Readout {
                percent,
                fonts: LayoutFonts::new(fonts),
                paragraph: numeric_readout(
                    fonts,
                    &format!("{percent}{}", self.suffix),
                    self.style.font_size,
                    self.style.font_families,
                    self.style.text,
                    READOUT_WIDTH,
                ),
            });
        }
        if let Some(readout) = &self.readout {
            readout.paragraph.paint(
                canvas,
                (
                    self.bounds.right - READOUT_WIDTH,
                    self.bounds.center_y() - readout.paragraph.height() * 0.5,
                ),
            );
        }
        Ok(())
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
        let mut node = Node::new(Role::Slider);
        node.set_label(self.label.as_str());
        node.set_orientation(Orientation::Horizontal);
        node.set_bounds(rect_to_accesskit(self.bounds));
        let percent = self.value.percent();
        node.set_numeric_value(f64::from(percent));
        node.set_value(format!("{percent}{}", self.suffix));
        node.set_min_numeric_value(0.0);
        node.set_max_numeric_value(f64::from(FULL));
        node.set_numeric_value_step(1.0);
        for action in [
            Action::Focus,
            Action::Increment,
            Action::Decrement,
            Action::SetValue,
        ] {
            node.add_action(action);
        }
        let id = builder.push_node(path, node, Vec::new());
        if self.focused {
            builder.set_focus(id);
        }
        nodes.push(id);
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> Update<M> {
        if !path.is_empty() {
            return Update::none();
        }
        let changed = match (&request.action, &request.data) {
            (Action::Focus, _) => self.focus(true),
            (Action::Blur, _) => self.focus(false),
            (Action::Increment, _) => self.value.step(1),
            (Action::Decrement, _) => self.value.step(-1),
            (Action::SetValue, Some(ActionData::NumericValue(next))) if next.is_finite() => {
                self.value.set_percent(next.round() as i16)
            }
            _ => false,
        };
        Update::redraw_if(changed)
    }

    fn captures_pointer(&self) -> bool {
        self.dragging
    }

    fn has_focus(&self) -> bool {
        self.focused
    }

    fn clear_focus(&mut self) -> bool {
        self.focus(false)
    }

    fn focus_first(&mut self) -> bool {
        self.focus(true)
    }

    fn focused_rect(&self) -> Option<Rect> {
        self.focused.then_some(self.bounds)
    }

    fn cursor_icon(&self) -> CursorIcon {
        if self.hovered || self.dragging {
            CursorIcon::Pointer
        } else {
            CursorIcon::Default
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        appearance::theme::Appearance,
        graphics::{surfaces, text::FontMgr},
    };

    fn slider() -> PercentageSlider {
        let mut slider = PercentageSlider::new(
            PercentageHandle::new(0.12345),
            "",
            "%",
            Appearance::Dark.slider_style(),
        );
        slider.bounds = Rect::from_xywh(10.0, 5.0, 220.0, HEIGHT);
        slider
    }

    #[test]
    fn changing_digits_preserves_the_width_of_the_painted_readout() {
        let fonts = FontContext::new(FontMgr::new());
        let mut surface = surfaces::raster_n32_premul((240, 40)).unwrap();
        let mut slider = slider();
        let mut readout_width = |percent| {
            slider.value.set_percent(percent);
            Widget::<()>::draw(&mut slider, surface.canvas(), &fonts, false).unwrap();
            slider.readout.as_ref().unwrap().paragraph.longest_line()
        };
        assert_eq!(readout_width(11), readout_width(88));
    }

    #[test]
    fn drag_captures_real_motion_and_release_while_passive_hit_testing_preserves_the_value() {
        let mut slider = slider();
        let track = slider.track();
        let at = |value| Point::new(slider_value_to_x(track, value), track.center_y());
        slider.pointer_moved(at(0.0));
        assert_eq!(slider.value.fraction(), 0.12345);
        assert!(slider.mouse_button(ElementState::Pressed, Some(at(0.5))));
        assert!(Widget::<()>::captures_pointer(&slider));
        assert_eq!(slider.value.fraction(), 0.5);
        Widget::<()>::handle_event(&mut slider, Event::PointerPosition { position: at(0.0) });
        assert_eq!(slider.value.fraction(), 0.5);
        assert!(slider.pointer_moved(at(0.37)));
        assert_eq!(slider.value.fraction(), 0.37);
        assert!(slider.mouse_button(
            ElementState::Released,
            Some(Point::new(track.right + 100.0, track.bottom))
        ));
        assert_eq!(slider.value.fraction(), 1.0);
        assert!(!Widget::<()>::captures_pointer(&slider));
        slider.mouse_button(ElementState::Pressed, Some(at(0.0)));
        Widget::<()>::handle_event(&mut slider, Event::WindowFocused(false));
        slider.pointer_moved(at(0.5));
        assert_eq!(slider.value.fraction(), 0.0);
    }

    #[test]
    fn keyboard_steps_and_endpoints_use_the_displayed_percentage() {
        let slider = slider();
        for (key, next) in [
            (NamedKey::ArrowUp, 13),
            (NamedKey::PageUp, 23),
            (NamedKey::ArrowLeft, 22),
            (NamedKey::PageDown, 12),
            (NamedKey::End, 100),
            (NamedKey::Home, 0),
        ] {
            assert_eq!(slider.adjust(&Key::Named(key)), Some(true));
            assert_eq!(slider.value.percent(), next);
        }
        assert_eq!(slider.adjust(&Key::Named(NamedKey::ArrowDown)), Some(false));
    }
}
