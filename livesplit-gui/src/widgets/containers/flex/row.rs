//! A horizontal flex container that lays its children out left to right.
//!
//! Child rectangles come from [`super::flex_layout`]. The container retains
//! measurement and placement; [`super::child_dispatch`] owns common event selection
//! and child queries. Native focus and scheduling belong to the runtime.

use crate::{
    AccessibilityBuilder, EditingContext, FontContext, FrameRequest, GuiResult, ImeCursorArea,
    graphics::{Canvas, Point, Rect},
    interaction::events::CursorIcon,
    widgets::{
        Event, Measure, TabStart, Update, Widget,
        containers::{
            align::VerticalAlign,
            child_dispatch::{self, ChildEventRouter},
            flex::layout::{FlexKind, FlexLayoutCache, compute_flex_child_rects},
            form_field,
        },
    },
};
use accesskit::{ActionRequest, NodeId};

/// How many measurement widths a row remembers. Parents ask for a row's size at
/// a few widths per frame (such as a flex parent's min-content, max-content
/// and final width), so one
/// entry would be replaced before it was ever asked for again.
const MEASURE_CACHE_WIDTHS: usize = 4;

pub struct Row<Message> {
    children: Vec<Box<dyn Widget<Message>>>,
    spacing: f32,
    form_field: bool,
    vertical_align: VerticalAlign,
    rect: Rect,
    layout_cache: FlexLayoutCache,
    /// Measurement lays the children out against a tall probe rectangle. It
    /// keeps its own caches, most recently used last, so measuring never
    /// replaces the geometry `layout` reuses: sharing one cache made every
    /// measure and layout call per frame recompute the other's flex tree.
    measure_caches: Vec<FlexLayoutCache>,
    event_router: ChildEventRouter,
}

impl<Message> Default for Row<Message> {
    fn default() -> Self {
        Self::new()
    }
}

impl<Message> Row<Message> {
    pub fn new() -> Self {
        Self {
            children: Vec::new(),
            spacing: 0.0,
            form_field: false,
            vertical_align: VerticalAlign::Center,
            rect: Rect::new_empty(),
            layout_cache: FlexLayoutCache::default(),
            measure_caches: Vec::new(),
            event_router: ChildEventRouter::default(),
        }
    }

    /// Group this form field for assistive technology. Its first child holds
    /// the visible caption, and subsequent children hold the controls.
    pub fn as_form_field(mut self) -> Self {
        self.form_field = true;
        self
    }

    pub fn spacing(mut self, spacing: f32) -> Self {
        self.spacing = spacing;
        self
    }

    pub fn vertical_align(mut self, vertical_align: VerticalAlign) -> Self {
        self.vertical_align = vertical_align;
        self
    }

    pub fn push<W>(mut self, child: W) -> Self
    where
        W: Widget<Message> + 'static,
    {
        self.children.push(Box::new(child));
        self
    }
}

impl<Message> Widget<Message> for Row<Message> {
    fn handle_event(&mut self, event: Event<'_>) -> Update<Message> {
        self.event_router.dispatch_in(
            &mut self.children,
            self.rect,
            self.layout_cache.child_rects(),
            event,
        )
    }

    fn append_accessibility(
        &self,
        builder: &mut AccessibilityBuilder,
        path: &mut Vec<usize>,
        nodes: &mut Vec<NodeId>,
    ) {
        if self.form_field {
            form_field::append_group(&self.children, self.rect, builder, path, nodes);
        } else {
            child_dispatch::append_accessibility_children(&self.children, builder, path, nodes);
        }
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> Update<Message> {
        child_dispatch::route_accessibility_action(&mut self.children, path, request)
    }

    fn set_viewport(&mut self, viewport: Rect) {
        child_dispatch::set_viewport_in_children(&mut self.children, viewport);
    }

    fn captures_pointer(&self) -> bool {
        child_dispatch::captures_pointer_in_children(&self.children)
    }

    fn tab_start(&self) -> Option<TabStart> {
        self.event_router.tab_start()
    }

    fn has_focus(&self) -> bool {
        child_dispatch::has_focus_in_children(&self.children)
    }

    fn clear_focus(&mut self) -> bool {
        self.event_router.clear_focus(&mut self.children)
    }

    fn focus_first(&mut self) -> bool {
        self.event_router.focus_first(&mut self.children)
    }

    fn focus_last(&mut self) -> bool {
        self.event_router.focus_last(&mut self.children)
    }

    fn advance_focus_within(&mut self, backwards: bool) -> bool {
        self.event_router
            .advance_focus_within(&mut self.children, backwards)
    }

    fn should_dispatch_tab_to_focused_child(&self, backwards: bool) -> bool {
        child_dispatch::should_dispatch_tab_to_focused_child(&self.children, backwards)
    }

    fn frame_request(&self) -> FrameRequest {
        child_dispatch::frame_request_in_children(&self.children)
    }

    fn measure(&mut self, fonts: &FontContext, available_width: f32) -> GuiResult<Measure> {
        let available_width = available_width.max(0.0);
        let cache = measure_cache_for(&mut self.measure_caches, available_width);
        let child_rects = compute_flex_child_rects(
            cache,
            &mut self.children,
            fonts,
            Rect::from_xywh(0.0, 0.0, available_width, 10_000.0),
            FlexKind::Row {
                spacing: self.spacing,
                // Measurement asks for natural height. Stretching against the
                // probe's finite height would turn every row into a 10,000px
                // row; only layout may stretch children to the assigned height.
                vertical_align: if matches!(self.vertical_align, VerticalAlign::Stretch) {
                    VerticalAlign::Start
                } else {
                    self.vertical_align
                },
            },
        )?;

        let width = child_rects
            .iter()
            .fold(0.0_f32, |max_width, rect| max_width.max(rect.right));
        let max_height = child_rects
            .iter()
            .fold(0.0_f32, |max_height, rect| max_height.max(rect.height()));

        Ok(Measure {
            width: width.min(available_width),
            height: max_height,
        })
    }

    fn layout(&mut self, fonts: &FontContext, rect: Rect) -> GuiResult<()> {
        self.rect = rect;
        let child_rects = compute_flex_child_rects(
            &mut self.layout_cache,
            &mut self.children,
            fonts,
            rect,
            FlexKind::Row {
                spacing: self.spacing,
                vertical_align: self.vertical_align,
            },
        )?;

        for (child, &child_rect) in self.children.iter_mut().zip(child_rects) {
            child.layout(fonts, child_rect)?;
        }

        Ok(())
    }

    fn draw(&mut self, canvas: &Canvas, fonts: &FontContext, caret_visible: bool) -> GuiResult<()> {
        child_dispatch::draw_children_in_clip(
            &mut self.children,
            self.layout_cache.child_rects(),
            canvas,
            fonts,
            caret_visible,
        )
    }

    fn ime_allowed(&self) -> bool {
        child_dispatch::ime_allowed_in_children(&self.children)
    }

    fn ime_cursor_area(&self) -> Option<ImeCursorArea> {
        child_dispatch::ime_cursor_area_in_children(&self.children)
    }

    fn contains_focused_text(&self, position: Point) -> bool {
        child_dispatch::contains_focused_text(&self.children, position)
    }

    fn editing(&self) -> Option<EditingContext> {
        child_dispatch::editing_in_children(&self.children)
    }

    fn focused_rect(&self) -> Option<Rect> {
        child_dispatch::focused_rect_in_children(&self.children)
    }

    fn cursor_icon(&self) -> CursorIcon {
        child_dispatch::cursor_icon_in_children(&self.children)
    }
}

/// The measurement cache for `width`, reusing the entry computed at that width
/// or replacing the least recently used one. Entries are revalidated by the
/// flex engine, so this only decides which geometry is worth keeping.
fn measure_cache_for(caches: &mut Vec<FlexLayoutCache>, width: f32) -> &mut FlexLayoutCache {
    let existing = caches.iter().position(|cache| {
        cache
            .bounds()
            .is_some_and(|bounds| bounds.width().to_bits() == width.to_bits())
    });

    let cache = match existing {
        Some(index) => caches.remove(index),
        None if caches.len() < MEASURE_CACHE_WIDTHS => FlexLayoutCache::default(),
        None => {
            // Reuse the oldest entry's allocations for the new width.
            let mut oldest = caches.remove(0);
            oldest.invalidate();
            oldest
        }
    };

    caches.push_mut(cache)
}

#[cfg(test)]
mod tests {
    use crate::{graphics::text::FontMgr, widgets::containers::flex::row::*};

    /// A child whose size depends on the offered width, without text.
    struct Fixed;

    impl Widget<()> for Fixed {
        fn handle_event(&mut self, _: Event<'_>) -> Update<()> {
            Update::none()
        }

        fn measure(&mut self, _: &FontContext, available_width: f32) -> GuiResult<Measure> {
            Ok(Measure {
                width: available_width.min(40.0),
                height: 12.0,
            })
        }
    }

    fn cached_geometry(row: &Row<()>) -> (*const Rect, Vec<*const Rect>) {
        let mut measured: Vec<_> = row
            .measure_caches
            .iter()
            .map(|cache| cache.child_rects().as_ptr())
            .collect();
        measured.sort();
        (row.layout_cache.child_rects().as_ptr(), measured)
    }

    #[test]
    fn measuring_at_several_widths_keeps_every_cached_geometry() -> GuiResult<()> {
        let fonts = FontContext::new(FontMgr::new());
        let mut row = Row::new().spacing(4.0).push(Fixed).push(Fixed);
        let rect = Rect::from_xywh(3.0, 5.0, 200.0, 12.0);
        // A flex parent asks for several widths before laying the row out;
        // each frame repeats the same sequence.
        let widths = [200.0, 90.0, 60.0];
        let frame = |row: &mut Row<()>| -> GuiResult<Vec<(f32, f32)>> {
            let measures = widths
                .iter()
                .map(|&width| {
                    let measure = row.measure(&fonts, width)?;
                    Ok((measure.width, measure.height))
                })
                .collect::<GuiResult<_>>()?;
            row.layout(&fonts, rect)?;
            Ok(measures)
        };

        let first = frame(&mut row)?;
        let cached = cached_geometry(&row);

        for _ in 0..3 {
            assert_eq!(frame(&mut row)?, first);
            assert_eq!(
                cached_geometry(&row),
                cached,
                "measuring must not replace the layout geometry or another width's"
            );
        }

        let mut cold = Row::new().spacing(4.0).push(Fixed).push(Fixed);
        assert_eq!(frame(&mut cold)?, first);
        Ok(())
    }
}
