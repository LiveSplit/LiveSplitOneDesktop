//! Segmented-control state, event routing, layout and painting.
//!
//! Each segment is as wide as its label plus the style's padding on both
//! sides. Surplus width first widens the narrowest segments, so labels that
//! fit side by side get equal segments, and missing width first narrows the
//! widest, whose labels then end in an ellipsis on their single line. A short
//! label is cut only once every longer one has shrunk to its width.
//!
//! Callers supply content and style data. Palette policy and the shared style
//! vocabulary live elsewhere; callers keep mutable control state on the UI thread.
//! Construction captures caller-supplied styles and does not own preference policy.

pub use crate::style_model::{SegmentedControlColors, SegmentedControlStyle};
use crate::{
    AccessibilityBuilder, FontContext, GuiResult,
    accessibility::{is_accessible_rect, rect_to_accesskit},
    drawing::{draw_round_rect_stroke, draw_vertical_gradient_rect, inset_rect},
    graphics::{Canvas, Color, Paint, Point, RRect, Rect, paint, text::LayoutFonts},
    input::{CursorIcon, ElementState, Key, MouseButton, NamedKey},
    style_model::SurfaceStyle,
    widgets::{
        Event, Measure, Update, Widget,
        text::{build_ellipsized_line, measure_text},
    },
};
use accesskit::{Action, ActionRequest, Node, NodeId, Role};
use std::{cell::RefCell, rc::Rc};

#[derive(Clone)]
struct SegmentedControlState {
    items: Vec<String>,
    selected: usize,
    /// Advances whenever `items` is replaced, so controls sharing this state
    /// know their measured label widths are stale without comparing labels.
    revision: u64,
}

pub struct SegmentedControlHandle(Rc<RefCell<SegmentedControlState>>);

impl Clone for SegmentedControlHandle {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl SegmentedControlHandle {
    pub fn new<I, S>(items: I, selected: usize) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let items = items.into_iter().map(Into::into).collect::<Vec<_>>();
        let selected = if items.is_empty() {
            0
        } else {
            selected.min(items.len() - 1)
        };

        Self(Rc::new(RefCell::new(SegmentedControlState {
            items,
            selected,
            revision: 0,
        })))
    }

    pub fn items(&self) -> Vec<String> {
        self.0.borrow().items.clone()
    }

    pub fn set_items<I, S>(&self, items: I)
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        // Update the shared handle so existing widget trees see translated
        // labels without replacing the control or losing its active tab.
        let mut state = self.0.borrow_mut();
        state.items = items.into_iter().map(Into::into).collect();
        state.selected = state.selected.min(state.items.len().saturating_sub(1));
        state.revision = state.revision.wrapping_add(1);
    }

    pub fn selected(&self) -> usize {
        self.0.borrow().selected
    }

    pub fn set_selected(&self, selected: usize) -> bool {
        let mut state = self.0.borrow_mut();

        if state.items.is_empty() {
            return false;
        }

        let selected = selected.min(state.items.len() - 1);

        if state.selected == selected {
            return false;
        }

        state.selected = selected;
        true
    }
}

/// Segment geometry derived from the labels' measured widths. It is kept
/// between frames so that hit testing and steady-state painting do not
/// reshape every label; it is rebuilt when the labels, the style or the font
/// inputs change, and redistributed when the control's width changes.
#[derive(Default)]
struct SegmentLayout {
    /// The label revision `natural_widths` were measured for; `None` before
    /// the first measurement and after a style change.
    revision: Option<u64>,
    /// The fonts and locale the widths were measured with: a new UI locale
    /// can pick other fallback fonts for the same labels.
    fonts: Option<LayoutFonts>,
    /// Each label's single-line width plus the padding on both of its sides.
    natural_widths: Vec<f32>,
    /// The control width `right_edges` divide; `None` until distributed.
    distributed_width: Option<f32>,
    /// Each segment's right edge as an offset from the control's left edge.
    right_edges: Vec<f32>,
}

pub struct SegmentedControl {
    handle: SegmentedControlHandle,
    style: SurfaceStyle<SegmentedControlStyle>,
    segments: SegmentLayout,
    rect: Rect,
    cursor_position: Point,
    hovered_index: Option<usize>,
    focused: bool,
    focus_visible: bool,
}

impl SegmentedControl {
    /// Captures the supplied style; the caller chooses its appearance.
    /// The shared model retains its selection and labels; construction neither
    /// reads nor modifies them and requests no frames.
    pub fn new_with_style(
        handle: SegmentedControlHandle,
        style: impl Into<SurfaceStyle<SegmentedControlStyle>>,
    ) -> Self {
        Self {
            handle,
            style: style.into(),
            segments: SegmentLayout::default(),
            rect: Rect::new_empty(),
            cursor_position: Point::new(0.0, 0.0),
            hovered_index: None,
            focused: false,
            focus_visible: false,
        }
    }

    pub fn with_style(mut self, style: SegmentedControlStyle) -> Self {
        self.style = style.into();
        // The font and padding the widths were measured with may have changed.
        self.segments.revision = None;
        self
    }

    /// Measures the labels again if they, the style or the font inputs
    /// changed since the last measurement. Only those changes shape text
    /// here; resizing merely redistributes the cached widths.
    fn measure_labels(&mut self, fonts: &FontContext) {
        let state = self.handle.0.borrow();

        if self.segments.revision == Some(state.revision)
            && self
                .segments
                .fonts
                .as_ref()
                .is_some_and(|measured| measured.matches(fonts))
        {
            return;
        }

        let style = &self.style;
        self.segments.natural_widths.clear();
        self.segments
            .natural_widths
            .extend(state.items.iter().map(|label| {
                // The measured width is rounded up and a pixel wider than the
                // text, so a segment given exactly this width still fits its
                // label despite the float error of summing segment edges.
                measure_text(
                    fonts,
                    label,
                    style.font_size,
                    style.font_families,
                    f32::INFINITY,
                    false,
                    false,
                )
                .width
                    + style.padding_x * 2.0
            }));
        self.segments.revision = Some(state.revision);
        self.segments.fonts = Some(LayoutFonts::new(fonts));
        self.segments.distributed_width = None;
    }

    /// Measures the labels if needed and divides the current width among them.
    fn update_segments(&mut self, fonts: &FontContext) {
        self.measure_labels(fonts);
        let width = self.rect.width();

        if self.segments.distributed_width != Some(width) {
            distribute_widths(
                &self.segments.natural_widths,
                width,
                &mut self.segments.right_edges,
            );
            self.segments.distributed_width = Some(width);
        }
    }

    /// The segment edges for the current labels and width, if they have been
    /// computed since either last changed.
    fn current_right_edges(&self) -> Option<&[f32]> {
        let segments = &self.segments;
        (segments.revision == Some(self.handle.0.borrow().revision)
            && segments.distributed_width == Some(self.rect.width()))
        .then_some(&segments.right_edges)
    }

    fn segment_rect(&self, index: usize, count: usize) -> Rect {
        let (left, right) = match self.current_right_edges() {
            Some(right_edges) if right_edges.len() == count => (
                index.checked_sub(1).map_or(0.0, |left| right_edges[left]),
                right_edges[index],
            ),
            // Event handling has no fonts to measure with. Labels replaced
            // since the last layout or paint are split evenly until the next
            // paint measures them, which the replacement's redraw brings.
            _ => {
                let width = self.rect.width() / count.max(1) as f32;
                (width * index as f32, width * (index + 1) as f32)
            }
        };

        Rect::from_xywh(
            self.rect.left + left,
            self.rect.top,
            (right - left).max(0.0),
            self.rect.height(),
        )
    }

    fn hit_index(&self, point: Point) -> Option<usize> {
        let count = self.handle.0.borrow().items.len();
        (0..count).find(|&index| {
            let rect = self.segment_rect(index, count);
            point.x >= rect.left
                && point.x <= rect.right
                && point.y >= rect.top
                && point.y <= rect.bottom
        })
    }
}

/// Divides `width` among segments whose labels need `natural_widths`, writing
/// each segment's right edge, as an offset from the control's left edge, to
/// `right_edges`; the last edge is exactly `width`.
///
/// When the labels fit, the narrowest segments widen to a common width until
/// the surplus is used up, so the control looks evenly divided wherever the
/// longest label allows it. When they do not fit, the widest segments narrow
/// to a common width instead, so the longest labels are cut first and short
/// ones stay whole as long as possible. Both directions meet at the natural
/// widths, so resizing never makes a segment jump.
fn distribute_widths(natural_widths: &[f32], width: f32, right_edges: &mut Vec<f32>) {
    right_edges.clear();
    let width = width.max(0.0);
    let grow = natural_widths.iter().sum::<f32>() <= width;
    let level = common_width(natural_widths, width, grow);
    let mut right = 0.0;

    for (index, &natural) in natural_widths.iter().enumerate() {
        right += if grow {
            natural.max(level)
        } else {
            natural.min(level)
        };

        right_edges.push(if index + 1 == natural_widths.len() {
            width
        } else {
            f32::min(right, width)
        });
    }
}

/// The common width that segments grow (or shrink) to while the others keep
/// their natural width, such that all of them add up to `width`: the level
/// solving `Σ max(natural, level) = width` when growing and
/// `Σ min(natural, level) = width` when shrinking.
///
/// Starting from an even split, every segment that would not reach the level
/// keeps its natural width, and the rest share what remains. Fixing segments
/// only moves the level further away from them, so the fixed set only grows
/// and at most one round per segment settles it; the round limit merely
/// guards against float rounding undoing that monotony.
fn common_width(natural_widths: &[f32], width: f32, grow: bool) -> f32 {
    let mut level = width / natural_widths.len().max(1) as f32;

    for _ in 0..natural_widths.len() {
        let (kept_width, kept) = natural_widths
            .iter()
            .filter(|&&natural| {
                if grow {
                    natural > level
                } else {
                    natural < level
                }
            })
            .fold((0.0, 0), |(sum, count), natural| (sum + natural, count + 1));
        let leveled = natural_widths.len() - kept;

        if leveled == 0 {
            break;
        }

        let next = (width - kept_width) / leveled as f32;

        if next == level {
            break;
        }

        level = next;
    }

    level
}

impl<Message> Widget<Message> for SegmentedControl {
    fn handle_event(&mut self, event: Event<'_>) -> Update<Message> {
        match event {
            // Activation must not grant keyboard focus to an untouched control.
            Event::WindowFocused(true) => Update::none(),
            Event::Focused(focused) | Event::WindowFocused(focused) => {
                let changed = self.focused != focused || (!focused && self.focus_visible);
                self.focused = focused;

                if !focused {
                    self.focus_visible = false;
                }

                Update::redraw_if(changed)
            }

            Event::CursorMoved { position, .. } | Event::PointerPosition { position } => {
                self.cursor_position = position;
                let hovered_index = self.hit_index(position);
                let changed = self.hovered_index != hovered_index;
                self.hovered_index = hovered_index;
                Update::redraw_if(changed)
            }
            Event::CursorLeft => {
                self.cursor_position = Point::new(f32::NEG_INFINITY, f32::NEG_INFINITY);
                let changed = self.hovered_index.take().is_some();
                Update::redraw_if(changed)
            }

            Event::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => {
                let focused = self.hovered_index.is_some();
                let changed_focus = self.focused != focused || self.focus_visible;
                self.focused = focused;
                self.focus_visible = false;
                let changed = self
                    .hovered_index
                    .is_some_and(|index| self.handle.set_selected(index));
                Update::redraw_if(changed || changed_focus)
            }

            Event::KeyboardInput(event) if self.focused && event.state == ElementState::Pressed => {
                let items = self.handle.items();

                if items.is_empty() {
                    return Update::none();
                }

                let selected = self.handle.selected();

                let changed = match event.logical_key.as_ref() {
                    Key::Named(NamedKey::ArrowLeft) => {
                        self.handle.set_selected(selected.saturating_sub(1))
                    }
                    Key::Named(NamedKey::ArrowRight) => self
                        .handle
                        .set_selected((selected + 1).min(items.len() - 1)),
                    _ => false,
                };

                Update::redraw_if(changed)
            }
            _ => Update::none(),
        }
    }

    fn append_accessibility(
        &self,
        builder: &mut AccessibilityBuilder,
        path: &mut Vec<usize>,
        nodes: &mut Vec<NodeId>,
    ) {
        if !is_accessible_rect(self.rect) {
            return;
        }

        let state = self.handle.0.borrow();
        let mut group = Node::new(Role::TabList);
        group.set_bounds(rect_to_accesskit(self.rect));
        nodes.push(builder.push_choices(
            path,
            group,
            Role::Tab,
            state.items.iter().enumerate().map(|(index, label)| {
                (label.as_str(), self.segment_rect(index, state.items.len()))
            }),
            (!state.items.is_empty()).then_some(state.selected),
            self.focused,
        ));
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> Update<Message> {
        if path.is_empty() && request.action == Action::Focus {
            return Update::redraw_if(<Self as Widget<Message>>::focus_first(self));
        }
        let &[index] = path else {
            return Update::none();
        };
        if index >= self.handle.0.borrow().items.len() {
            return Update::none();
        }

        match request.action {
            // Keyboard focus follows the selected tab. Its logical path also
            // identifies the same tab when the editor rebuilds its chrome.
            Action::Focus | Action::Click => {
                let selected = self.handle.set_selected(index);
                let focused = <Self as Widget<Message>>::focus_first(self);
                Update::redraw_if(selected || focused)
            }
            _ => Update::none(),
        }
    }

    fn has_focus(&self) -> bool {
        self.focused
    }

    fn clear_focus(&mut self) -> bool {
        let changed = self.focused || self.focus_visible;
        self.focused = false;
        self.focus_visible = false;
        changed
    }

    fn focus_first(&mut self) -> bool {
        let changed = !self.focused || !self.focus_visible;
        self.focused = true;
        self.focus_visible = true;
        changed
    }

    fn measure(&mut self, fonts: &FontContext, available_width: f32) -> GuiResult<Measure> {
        self.measure_labels(fonts);
        let width = self.segments.natural_widths.iter().sum::<f32>();

        Ok(Measure {
            width: width.min(available_width.max(0.0)),
            height: self.style.min_height,
        })
    }

    fn layout(&mut self, fonts: &FontContext, rect: Rect) -> GuiResult<()> {
        self.rect = rect;
        self.update_segments(fonts);
        Ok(())
    }

    fn draw(
        &mut self,
        canvas: &Canvas,
        fonts: &FontContext,
        _caret_visible: bool,
    ) -> GuiResult<()> {
        // The labels may have been replaced since the last layout.
        self.update_segments(fonts);
        let state = self.handle.0.borrow();
        let items = &state.items;

        if items.is_empty() {
            return Ok(());
        }

        draw_vertical_gradient_rounded(
            canvas,
            self.rect,
            self.style.border_radius,
            self.style.bottom_border_radius,
            self.style.colors.fill_top,
            self.style.colors.fill_bottom,
        );

        let clip_rrect = segmented_control_rrect(
            self.rect,
            self.style.border_radius,
            self.style.bottom_border_radius,
        );

        let save_count = canvas.save();
        canvas.clip_rrect(clip_rrect, true);

        let selected = state.selected;

        for (index, item) in items.iter().enumerate() {
            let segment_rect = self.segment_rect(index, items.len());
            let is_selected = index == selected;
            let (top_color, bottom_color) = if is_selected {
                (
                    self.style.colors.selected_fill_top,
                    self.style.colors.selected_fill_bottom,
                )
            } else if self.hovered_index == Some(index) {
                (
                    self.style.colors.hover_fill_top,
                    self.style.colors.hover_fill_bottom,
                )
            } else {
                (self.style.colors.fill_top, self.style.colors.fill_bottom)
            };

            draw_vertical_gradient_rect(canvas, segment_rect, top_color, bottom_color);

            if index > 0 {
                let mut divider = Paint::default();
                divider.set_anti_alias(true);
                divider.set_stroke_width(self.style.border_width);
                divider.set_color(self.style.colors.border);

                canvas.draw_line(
                    (segment_rect.left, segment_rect.top + 1.0),
                    (segment_rect.left, segment_rect.bottom - 1.0),
                    &divider,
                );
            }

            // The label keeps the padding clear on both sides; one that does
            // not fit ends in an ellipsis rather than wrapping onto lines the
            // control has no height for.
            let label_width = (segment_rect.width() - self.style.padding_x * 2.0).max(0.0);
            let paragraph = build_ellipsized_line(
                fonts,
                item,
                self.style.font_size,
                self.style.font_families,
                if is_selected {
                    self.style.colors.selected_text
                } else {
                    self.style.colors.text
                },
                label_width,
            );
            let origin = Point::new(
                segment_rect.left + (segment_rect.width() - paragraph.longest_line()) * 0.5,
                segment_rect.top + ((segment_rect.height() - paragraph.height()) * 0.5).max(0.0),
            );

            // A segment too narrow for even the ellipsis may see it overhang;
            // keep that inside the segment instead of over its neighbours.
            if paragraph.longest_line() > label_width {
                let save_count = canvas.save();
                canvas.clip_rect(segment_rect, true);
                paragraph.paint(canvas, origin);
                canvas.restore_to_count(save_count);
            } else {
                paragraph.paint(canvas, origin);
            }
        }

        canvas.restore_to_count(save_count);
        drop(state);

        let mut border = Paint::default();
        border.set_anti_alias(true);
        border.set_style(paint::Style::Stroke);
        border.set_stroke_width(if self.focus_visible {
            self.style.focused_border_width
        } else {
            self.style.border_width
        });
        border.set_color(if self.focus_visible {
            self.style.colors.focused_border
        } else {
            self.style.colors.border
        });

        draw_segmented_control_stroke(
            canvas,
            self.rect,
            self.style.border_radius,
            self.style.bottom_border_radius,
            self.style.draw_bottom_border,
            if self.focus_visible {
                self.style.focused_border_width
            } else {
                self.style.border_width
            },
            &border,
        );

        Ok(())
    }

    fn focused_rect(&self) -> Option<Rect> {
        self.focused.then_some(self.rect)
    }

    fn cursor_icon(&self) -> CursorIcon {
        if self.hovered_index.is_some() {
            CursorIcon::Pointer
        } else {
            CursorIcon::Default
        }
    }
}

fn draw_vertical_gradient_rounded(
    canvas: &Canvas,
    rect: Rect,
    top_radius: f32,
    bottom_radius: f32,
    top: Color,
    bottom: Color,
) {
    let save_count = canvas.save();

    canvas.clip_rrect(
        segmented_control_rrect(rect, top_radius, bottom_radius),
        true,
    );

    draw_vertical_gradient_rect(canvas, rect, top, bottom);
    canvas.restore_to_count(save_count);
}

fn segmented_control_rrect(rect: Rect, top_radius: f32, bottom_radius: f32) -> RRect {
    RRect::new_rect_radii(
        rect,
        &[
            Point::new(top_radius, top_radius),
            Point::new(top_radius, top_radius),
            Point::new(bottom_radius, bottom_radius),
            Point::new(bottom_radius, bottom_radius),
        ],
    )
}

fn draw_segmented_control_stroke(
    canvas: &Canvas,
    rect: Rect,
    top_radius: f32,
    bottom_radius: f32,
    draw_bottom_border: bool,
    stroke_width: f32,
    paint: &Paint,
) {
    let draw = |canvas: &Canvas| {
        if top_radius == bottom_radius {
            draw_round_rect_stroke(canvas, rect, top_radius, stroke_width, paint);
            return;
        }

        let inset = stroke_width * 0.5;

        canvas.draw_rrect(
            segmented_control_rrect(
                inset_rect(rect, inset),
                (top_radius - inset).max(0.0),
                (bottom_radius - inset).max(0.0),
            ),
            paint,
        );
    };

    if draw_bottom_border {
        draw(canvas);
        return;
    }

    let save_count = canvas.save();

    canvas.clip_rect(
        Rect::from_xywh(
            rect.left,
            rect.top,
            rect.width(),
            (rect.height() - stroke_width * 0.5).max(0.0),
        ),
        true,
    );

    draw(canvas);
    canvas.restore_to_count(save_count);
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod drawing_tests {
    //! Golden-pixel check for this control's gradient painting.
    use crate::{drawing::tests, widgets::segmented_control};
    use std::io;

    #[test]
    fn vertical_gradient_matches_raster_baseline() -> io::Result<()> {
        tests::assert_gradient_pixels(
            |canvas, rect, top, bottom, _| {
                segmented_control::draw_vertical_gradient_rect(canvas, rect, top, bottom);
            },
            true,
        )
    }
}
