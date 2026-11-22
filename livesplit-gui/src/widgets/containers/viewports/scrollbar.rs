//! Scrollbar painting and pointer geometry for both axes, including popup lists.
//!
//! The owner places the track and supplies extents in logical pixels. It owns
//! the scroll offset, pointer capture and wheel policy. Hover follows the painted
//! thumb. Grabbing and dragging use its resting size, even during a bounce.
//!
//! Offsets outside the scroll range are valid input: AppKit's elastic scrolling
//! (macOS) moves the content past either end while rubber-banding, and the
//! thumb then compresses against that end as AppKit's own scrollers do. Other
//! platforms clamp their offsets, so they never see a compressed thumb.

use crate::{
    appearance::styles::PanelStyle,
    graphics::{Canvas, Paint, Point, Rect},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Direction {
    Horizontal,
    Vertical,
}

impl Direction {
    pub(crate) fn coordinate(self, point: Point) -> f32 {
        match self {
            Self::Horizontal => point.x,
            Self::Vertical => point.y,
        }
    }

    /// Inset the track from the trailing edge of its host. A container with
    /// an external lane may move it across the axis, keeping its end margins.
    pub(crate) fn track(self, host: Rect, style: &PanelStyle) -> Rect {
        let margin = style.scrollbar_margin;
        let width = style.scrollbar_width;
        match self {
            Self::Vertical => Rect::from_xywh(
                host.right - margin - width,
                host.top + margin,
                width,
                (host.height() - 2.0 * margin).max(1.0),
            ),
            Self::Horizontal => Rect::from_xywh(
                host.left + margin,
                host.bottom - margin - width,
                (host.width() - 2.0 * margin).max(1.0),
                width,
            ),
        }
    }

    fn span(self, rect: Rect) -> ThumbSpan {
        let (start, length) = match self {
            Self::Horizontal => (rect.left, rect.width()),
            Self::Vertical => (rect.top, rect.height()),
        };
        ThumbSpan { start, length }
    }
}

/// The normal grab margin makes a narrow thumb easier to hit. A sidebar
/// restricts it to its own gap, and dropdowns keep adjacent rows clickable
/// right up to the painted track.
#[derive(Clone, Copy)]
pub(crate) enum HitArea {
    Padded,
    Clipped(Rect),
    Exact,
}

/// A track click jumps immediately; only a grab captures the pointer.
#[derive(Clone, Copy)]
pub(crate) enum Press {
    Grab(f32),
    Jump(f32),
}

#[derive(Clone, Copy)]
pub(crate) struct Scrollbar {
    pub(crate) track_rect: Rect,
    direction: Direction,
    axis: ThumbAxis,
    offset: f32,
    hit_area: HitArea,
    radius: f32,
}

impl Scrollbar {
    pub(crate) fn new(
        direction: Direction,
        track: Rect,
        visible: f32,
        content: f32,
        offset: f32,
        style: &PanelStyle,
        hit_area: HitArea,
    ) -> Self {
        let span = direction.span(track);
        let thickness = match direction {
            Direction::Horizontal => track.height(),
            Direction::Vertical => track.width(),
        };
        Self {
            track_rect: track,
            direction,
            axis: ThumbAxis {
                track_start: span.start,
                track_length: span.length,
                visible,
                content,
                min_thumb: style.scrollbar_min_thumb_height,
                thickness,
            },
            offset,
            hit_area,
            radius: style.scrollbar_radius,
        }
    }

    /// Center a vertical track in space already owned by the host. Narrow
    /// lanes (a popup's padding or a fixed gap) bound its painted width.
    pub(crate) fn vertical_in_lane(
        lane: Rect,
        visible: f32,
        content: f32,
        offset: f32,
        style: &PanelStyle,
        hit_area: HitArea,
    ) -> Self {
        let mut track = Direction::Vertical.track(lane, style);
        let width = style.scrollbar_width.min(lane.width());
        track.left = lane.center_x() - width * 0.5;
        track.right = track.left + width;
        Self::new(
            Direction::Vertical,
            track,
            visible,
            content,
            offset,
            style,
            hit_area,
        )
    }

    fn rect(self, span: ThumbSpan) -> Rect {
        let track = self.track_rect;
        match self.direction {
            Direction::Vertical => {
                Rect::from_xywh(track.left, span.start, track.width(), span.length)
            }
            Direction::Horizontal => {
                Rect::from_xywh(span.start, track.top, span.length, track.height())
            }
        }
    }

    fn contains(self, rect: Rect, point: Point) -> bool {
        const GRAB_MARGIN: f32 = 4.0;
        if let HitArea::Clipped(clip) = self.hit_area
            && (point.x < clip.left
                || point.x >= clip.right
                || point.y < clip.top
                || point.y > clip.bottom)
        {
            return false;
        }
        let margin = if matches!(self.hit_area, HitArea::Exact) {
            0.0
        } else {
            GRAB_MARGIN
        };
        point.x >= rect.left - margin
            && point.x <= rect.right + margin
            && point.y >= rect.top - margin
            && point.y <= rect.bottom + margin
    }

    pub(crate) fn track_contains(self, point: Point) -> bool {
        self.contains(self.track_rect, point)
    }

    pub(crate) fn highlighted(self, pointer: Option<Point>, dragging: bool) -> bool {
        dragging || pointer.is_some_and(|point| self.hovered(point))
    }

    /// Paint feedback follows the visible rounded thumb. The larger grab
    /// target remains available during a bounce and beside a narrow track.
    pub(crate) fn hovered(self, point: Point) -> bool {
        if !self.track_rect.contains(point) {
            return false;
        }
        let thumb = self.painted_thumb();
        if !thumb.contains(point) {
            return false;
        }
        let radius = self
            .radius
            .max(0.0)
            .min(thumb.width().min(thumb.height()) * 0.5);
        let dx = (radius - (point.x - thumb.left).min(thumb.right - point.x)).max(0.0);
        let dy = (radius - (point.y - thumb.top).min(thumb.bottom - point.y)).max(0.0);
        dx * dx + dy * dy <= radius * radius
    }

    /// Layout samples the native scroll origin after publishing the viewport
    /// size. The offset may lie outside the document during elastic scrolling.
    pub(crate) fn set_offset(&mut self, offset: f32) {
        self.offset = offset;
    }

    pub(crate) fn grab_offset(self, point: Point) -> Option<f32> {
        let thumb = self.axis.thumb(self.offset);
        self.contains(self.rect(thumb), point)
            .then(|| self.direction.coordinate(point) - thumb.start)
    }

    pub(crate) fn press(self, point: Point) -> Option<Press> {
        if !self.track_contains(point) {
            return None;
        }
        Some(self.grab_offset(point).map_or_else(
            || {
                Press::Jump(
                    self.click_progress(self.direction.coordinate(point)) * self.axis.max_scroll(),
                )
            },
            Press::Grab,
        ))
    }

    pub(crate) fn offset_for_drag(self, coordinate: f32, grab: f32) -> f32 {
        self.progress_for_drag(coordinate, grab) * self.axis.max_scroll()
    }

    pub(crate) fn click_progress(self, coordinate: f32) -> f32 {
        self.progress_for_drag(coordinate, self.axis.resting_length() * 0.5)
    }

    pub(crate) fn progress_for_drag(self, coordinate: f32, grab: f32) -> f32 {
        let travel = self.axis.track_length - self.axis.resting_length();
        if travel <= f32::EPSILON {
            return 0.0;
        }
        ((coordinate - grab - self.axis.track_start) / travel).clamp(0.0, 1.0)
    }

    pub(crate) fn painted_thumb(self) -> Rect {
        self.rect(self.axis.painted(self.offset))
    }

    pub(crate) fn draw(self, canvas: &Canvas, style: &PanelStyle, highlighted: bool) {
        let mut paint = Paint::default();
        paint.set_anti_alias(true);
        paint.set_color(style.scrollbar_track);
        let radius = self.radius;
        canvas.draw_round_rect(self.track_rect, radius, radius, &paint);
        paint.set_color(if highlighted {
            style.scrollbar_thumb_hover
        } else {
            style.scrollbar_thumb
        });
        canvas.draw_round_rect(self.painted_thumb(), radius, radius, &paint);
    }
}

/// One scrollbar axis: the track the thumb moves along and the extent it
/// represents.
#[derive(Clone, Copy)]
struct ThumbAxis {
    /// Where the track starts along the axis.
    track_start: f32,
    /// The track's length along the axis.
    track_length: f32,
    /// How much of the content is visible at once.
    visible: f32,
    /// The content's total length.
    content: f32,
    /// The shortest thumb that remains easy to grab, however long the content.
    min_thumb: f32,
    /// The track's size across the axis. A compressed thumb gets no shorter,
    /// so at most it becomes a round dot instead of vanishing.
    thickness: f32,
}

/// A thumb's start along the axis and its length.
#[derive(Clone, Copy, Debug, PartialEq)]
struct ThumbSpan {
    start: f32,
    length: f32,
}

impl ThumbAxis {
    /// The resting thumb for the content scrolled by `offset`, which hit
    /// testing, dragging and track clicks use. The thumb's length is the
    /// visible fraction of the content, never shorter than `min_thumb` nor
    /// longer than the track, and it travels the rest of the track as the
    /// offset goes from the start to the end of the scroll range. Offsets past
    /// either end count as that end.
    fn thumb(self, offset: f32) -> ThumbSpan {
        let length = self.resting_length();
        let max_scroll = self.max_scroll();
        let travel = (self.track_length - length).max(0.0);
        let start = if max_scroll <= f32::EPSILON {
            self.track_start
        } else {
            self.track_start + (offset / max_scroll).clamp(0.0, 1.0) * travel
        };

        ThumbSpan { start, length }
    }

    /// The thumb as painted. Within the scroll range it is the resting thumb.
    /// Past either end of a non-empty range it stays at that end of the track
    /// and shrinks to the part of the visible area that still shows content:
    /// by `(visible - overscroll) / visible`, down to `thickness`.
    ///
    /// Only painting compresses. Pointer interaction keeps the resting thumb,
    /// which contains the painted one: a drag that starts during a bounce must
    /// measure its movement against the thumb length it ends with, or the
    /// offset would jump once the bounce settles.
    fn painted(self, offset: f32) -> ThumbSpan {
        let max_scroll = self.max_scroll();
        let overscroll = if offset < 0.0 {
            -offset
        } else {
            (offset - max_scroll).max(0.0)
        };
        // Content that fits has no range to overscroll; AppKit does not
        // rubber-band it either (its elasticity is off).
        if overscroll <= 0.0 || max_scroll <= f32::EPSILON || self.visible <= 0.0 {
            return self.thumb(offset);
        }

        let resting = self.resting_length();
        let remaining = ((self.visible - overscroll) / self.visible).max(0.0);
        let length = (resting * remaining).max(self.thickness).min(resting);
        let start = if offset < 0.0 {
            self.track_start
        } else {
            self.track_start + self.track_length - length
        };

        ThumbSpan { start, length }
    }

    fn resting_length(self) -> f32 {
        (self.track_length * self.visible_fraction())
            .max(self.min_thumb)
            .min(self.track_length)
    }

    /// The share of the content that is visible. Content without length is
    /// entirely visible.
    fn visible_fraction(self) -> f32 {
        if self.content > 0.0 {
            (self.visible / self.content).clamp(0.0, 1.0)
        } else {
            1.0
        }
    }

    fn max_scroll(self) -> f32 {
        (self.content - self.visible).max(0.0)
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        appearance::theme::Appearance,
        graphics::{Point, Rect},
        widgets::containers::viewports::scrollbar::{
            Direction, HitArea, Press, Scrollbar, ThumbAxis, ThumbSpan,
        },
    };

    const AXIS: ThumbAxis = ThumbAxis {
        track_start: 10.0,
        track_length: 200.0,
        visible: 100.0,
        content: 400.0,
        min_thumb: 40.0,
        thickness: 8.0,
    };

    #[test]
    fn hover_tracks_the_compressed_paint_while_the_resting_thumb_is_still_grabbable() {
        let style = Appearance::Dark.panel_style();
        let track = Rect::from_xywh(10.0, 10.0, 10.0, 200.0);
        let bar = Scrollbar::new(
            Direction::Vertical,
            track,
            100.0,
            400.0,
            -60.0,
            &style,
            HitArea::Padded,
        );
        let thumb = bar.painted_thumb();
        let rounded_corner = Point::new(thumb.left + 0.1, thumb.top + 0.1);
        let below_paint = Point::new(thumb.center_x(), thumb.bottom + 2.0);
        assert!(bar.hovered(thumb.center()));
        for point in [rounded_corner, below_paint] {
            assert!(!bar.hovered(point));
            assert!(matches!(bar.press(point), Some(Press::Grab(_))));
        }
        let empty_track = Point::new(track.center_x(), track.bottom - 1.0);
        assert!(!bar.hovered(empty_track));
        assert!(matches!(bar.press(empty_track), Some(Press::Jump(_))));
    }

    #[test]
    fn pointer_input_uses_the_resting_thumb_on_both_axes_during_a_bounce() {
        let style = Appearance::Dark.panel_style();
        let host = Rect::from_xywh(13.0, 17.0, 200.0, 200.0);
        for direction in [Direction::Horizontal, Direction::Vertical] {
            let track = direction.track(host, &style);
            let bar = Scrollbar::new(
                direction,
                track,
                100.0,
                400.0,
                -50.0,
                &style,
                HitArea::Padded,
            );
            let resting = bar.rect(bar.axis.thumb(bar.offset));
            let middle = track.center();
            // The end of the resting thumb is outside the compressed paint.
            let mut grab_point = resting.center();
            match direction {
                Direction::Vertical => grab_point.y = resting.bottom - 1.0,
                Direction::Horizontal => grab_point.x = resting.right - 1.0,
            }
            assert!(!bar.painted_thumb().contains(grab_point));
            let Some(Press::Grab(grab)) = bar.press(grab_point) else {
                panic!("the resting thumb captures the drag");
            };
            assert_eq!(
                bar.offset_for_drag(direction.coordinate(grab_point), grab),
                0.0
            );
            let Some(Press::Jump(offset)) = bar.press(middle) else {
                panic!("a track click jumps to its position");
            };
            assert_eq!(offset, 150.0);
            assert_eq!(
                bar.offset_for_drag(direction.coordinate(middle) + host.width() * 2.0, grab),
                300.0
            );
            assert!(bar.press(Point::new(host.left, host.top)).is_none());
        }
    }

    #[test]
    fn the_thumb_shows_the_visible_fraction_and_travels_the_rest_of_the_track() {
        assert_eq!(
            AXIS.thumb(0.0),
            ThumbSpan {
                start: 10.0,
                length: 50.0
            }
        );
        assert_eq!(AXIS.thumb(150.0).start, 10.0 + 75.0);
        assert_eq!(AXIS.thumb(300.0).start, 10.0 + 150.0);
    }

    #[test]
    fn the_thumb_keeps_its_minimum_length_and_fits_the_track() {
        let long = ThumbAxis {
            content: 10_000.0,
            ..AXIS
        };
        assert_eq!(long.thumb(0.0).length, 40.0);
        assert_eq!(long.thumb(long.content - long.visible).start, 10.0 + 160.0);

        let short_track = ThumbAxis {
            track_length: 20.0,
            ..AXIS
        };
        assert_eq!(short_track.thumb(0.0).length, 20.0);
    }

    #[test]
    fn elastic_overscroll_compresses_the_thumb_against_the_end_it_passed() {
        // Pulled 20 of the 100 visible units past the start: 80 % remain.
        assert_eq!(
            AXIS.painted(-20.0),
            ThumbSpan {
                start: 10.0,
                length: 40.0
            }
        );

        // Pulled 50 units past the end (300): half remains, pinned to the end.
        assert_eq!(
            AXIS.painted(350.0),
            ThumbSpan {
                start: 10.0 + 200.0 - 25.0,
                length: 25.0
            }
        );
    }

    #[test]
    fn interaction_keeps_the_resting_thumb_that_contains_the_painted_one() {
        for offset in [-20.0, 350.0] {
            let resting = AXIS.thumb(offset);
            let painted = AXIS.painted(offset);
            assert_eq!(resting.length, 50.0);
            assert!(resting.start <= painted.start);
            assert!(painted.start + painted.length <= resting.start + resting.length);
        }
        assert_eq!(AXIS.thumb(350.0), AXIS.thumb(300.0));
        assert_eq!(AXIS.painted(150.0), AXIS.thumb(150.0));
    }

    #[test]
    fn a_compressed_thumb_becomes_no_shorter_than_the_track_is_thick() {
        assert_eq!(AXIS.painted(-95.0).length, 8.0);
        assert_eq!(AXIS.painted(-500.0).length, 8.0);
        assert_eq!(AXIS.painted(1_000.0).start, 10.0 + 200.0 - 8.0);
    }

    #[test]
    fn content_shorter_than_one_point_keeps_its_true_visible_fraction() {
        let tiny = ThumbAxis {
            track_start: 0.0,
            track_length: 100.0,
            visible: 0.5,
            content: 0.75,
            min_thumb: 40.0,
            thickness: 8.0,
        };
        let length = tiny.thumb(0.0).length;
        assert!((length - 100.0 * 0.5 / 0.75).abs() < 1e-4, "{length}");

        let empty = ThumbAxis {
            visible: 0.0,
            content: 0.0,
            ..tiny
        };
        assert_eq!(empty.thumb(0.0).length, 100.0);
    }

    #[test]
    fn content_that_fits_keeps_the_thumb_at_the_start() {
        let fits = ThumbAxis {
            content: 80.0,
            ..AXIS
        };
        assert_eq!(
            fits.thumb(25.0),
            ThumbSpan {
                start: 10.0,
                length: 200.0
            }
        );
        assert_eq!(fits.painted(-25.0), fits.thumb(-25.0));
    }
}
