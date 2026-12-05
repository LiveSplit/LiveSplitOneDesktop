//! Caret navigation and hit testing on the retained paragraph, for the
//! portable editing engine.
//!
//! Maps pointer positions to text indices and moves the caret by lines, line
//! boundaries and pages, preserving the preferred column and the caret's
//! affinity at soft wraps. A native text editor does all of this itself, so
//! this module is compiled only with the portable engine (see
//! `text_input::controller`).

use crate::{
    graphics::{
        Point, Rect,
        text::{Affinity, LineMetrics},
    },
    text::{
        boundaries::utf8_range_to_utf16,
        editing::bindings as edit_bindings,
        editor::{TextInput, TextInputLayout, layout::FALLBACK_CARET_LINE_FRACTION},
        paragraph::{CaretPosition, LineEdge, WrapSpace, line_at, line_edge},
        selection::{Anchor, Hit},
    },
};

/// Which way a caret moves through a field's lines, by line, paragraph or
/// page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum VerticalDirection {
    Up,
    Down,
}

impl VerticalDirection {
    /// The neighboring line index in this direction, or None past the first
    /// line. Whether a line follows the last one is the paragraph's to say.
    fn step(self, line: usize) -> Option<usize> {
        match self {
            Self::Up => line.checked_sub(1),
            Self::Down => line.checked_add(1),
        }
    }

    /// The end of the text a movement in this direction stops at once no
    /// line is left: its start going up and its end going down.
    fn text_end(self, input: &TextInput) -> usize {
        match self {
            Self::Up => 0,
            Self::Down => input.text().len(),
        }
    }
}

impl TextInputLayout {
    /// Place the keyboard menu at the foot of the active selection end. A
    /// caret move can precede repaint, so resolve its current offset and wrap
    /// affinity against the same paragraph used for pointer hit testing.
    pub(crate) fn context_menu_position(&self, input: &TextInput, bounds: Rect) -> Option<Point> {
        let area = self.ime_cursor_area.as_ref();
        let point = if input.has_active_preedit()
            && let Some(area) = area
        {
            // The displayed composition can place the caret at the edge of a
            // clause even when its committed-text offset has not moved.
            Point::new(area.position.x, area.position.y + area.size.1)
        } else {
            let caret = self.caret_rect_with_height(input, self.line_height)?;
            // Password masks use an optically centered line box; the glyph's
            // ascent and descent alone do not locate its painted caret.
            let bottom = area
                .filter(|_| input.is_secret_masked() && !input.is_multiline())
                .map_or(caret.top + caret.height().ceil(), |area| {
                    area.position.y + area.size.1
                });
            Point::new(caret.left.round(), bottom)
        };

        // A container can move the field between paint and key dispatch.
        let point = point + (bounds.tl() - self.outer_rect.tl());
        Some(Point::new(
            point.x.max(bounds.left).min(bounds.right),
            point.y.max(bounds.top).min(bounds.bottom),
        ))
    }

    pub fn hit_test(&self, input: &TextInput, point: Point) -> TextInputHit {
        let hit = self.selection_hit(input, point, false);
        TextInputHit {
            text_index: hit.caret,
            affinity: hit.affinity,
            character: hit.word,
        }
    }

    /// Return committed-text positions from one hit on the displayed text.
    /// Only word drags need to resolve which side of a soft wrap was hit.
    pub(crate) fn selection_hit(
        &self,
        input: &TextInput,
        point: Point,
        dragging_word: bool,
    ) -> Hit<usize> {
        // An event can precede the next paint. A cached run boundary is only
        // meaningful for the value that supplied this layout's glyphs.
        let composition;
        let display_text = if input.has_active_preedit() {
            composition = input.display_text();
            composition.as_str()
        } else {
            input.text()
        };
        let boundaries = if input.is_secret_masked() || self.display_text != display_text {
            None
        } else {
            self.paragraph.boundaries()
        };
        let local = self.paragraph_point(point);

        Hit::in_paragraph(
            &self.paragraph,
            display_text,
            local,
            dragging_word,
            boundaries,
            |offset| input.display_to_text_index(offset),
        )
    }

    /// Shift-drag reuses a stored selection endpoint; Blink resolves that
    /// offset to its rendered inline fragment before comparing bidi levels.
    pub(crate) fn selection_anchor(&self, input: &TextInput) -> Anchor<usize> {
        let position = input.anchor();
        let boundary = self.paragraph.boundaries().and_then(|boundaries| {
            if input.is_secret_masked()
                || input.has_active_preedit()
                || self.display_text != input.text()
            {
                return None;
            }
            boundaries.existing_anchor(
                &self.paragraph,
                input.text(),
                CaretPosition::downstream(position),
                |i| i,
            )
        });
        Anchor { position, boundary }
    }

    fn paragraph_point(&self, point: Point) -> Point {
        Point::new(
            (point.x - self.text_origin.x).max(0.0),
            // Password masks can have a glyph-centered origin that differs
            // from the text area's top. Hit testing must use the paint origin.
            (point.y - self.text_origin.y).clamp(0.0, self.text_bounds.height()),
        )
    }

    /// Resolve both the byte offset and the visible drag caret from the same
    /// shaped hit. The drop must not disturb an active IME composition.
    pub(crate) fn drop_caret(&self, input: &TextInput, point: Point) -> Option<(usize, Rect)> {
        if !self.pointer_area.contains(point)
            || self.status_hit_test(point)
            || input.has_active_preedit()
        {
            return None;
        }
        let hit = self.selection_hit(input, point, false);
        let mut caret = self
            .local_caret_rect(
                CaretPosition {
                    offset: hit.caret,
                    affinity: hit.affinity,
                },
                self.line_height,
            )
            .with_offset(self.text_origin);
        // A caret at the rightmost visible edge still occupies its full width.
        let x = caret.left.clamp(
            self.text_bounds.left,
            (self.text_bounds.right - caret.width()).max(self.text_bounds.left),
        );
        caret = caret.with_offset((x - caret.left, 0.0));
        caret
            .intersect(self.text_bounds)
            .then_some((hit.caret, caret))
    }

    /// Move the caret to the line above or below, at the preferred horizontal
    /// position.
    ///
    /// Up on the first line moves to the start of the text and Down on the
    /// last line to its end, as in Chromium (`SelectionModifier`'s line
    /// movement falls back to the editable content's start or end); a
    /// single-line field has only that line. The preferred horizontal
    /// position survives, so moving back returns to the column the sequence
    /// started in. Returns whether the caret or selection changed: at the
    /// start or end there is nothing to do.
    pub(crate) fn move_vertical(
        &self,
        input: &mut TextInput,
        direction: VerticalDirection,
        extend: bool,
    ) -> bool {
        let display_text = input.display_text();
        let display_index = input.display_caret().unwrap_or(0);
        let preferred_x = input.preferred_x().unwrap_or_else(|| {
            self.local_caret_rect(
                CaretPosition {
                    offset: display_index,
                    affinity: input.caret_affinity(),
                },
                self.line_height * FALLBACK_CARET_LINE_FRACTION,
            )
            .left
        });
        let target_line = if input.is_multiline() {
            line_at(
                &self.paragraph,
                &display_text,
                CaretPosition {
                    offset: display_index,
                    affinity: input.caret_affinity(),
                },
            )
            .and_then(|line| direction.step(line))
            .and_then(|line| self.paragraph.get_line_metrics_at(line))
        } else {
            None
        };

        let Some(target_metrics) = target_line else {
            let before = caret_state(input);
            let edge = direction.text_end(input);
            input.set_selection(if extend { input.anchor() } else { edge }, edge);
            input.set_preferred_x(Some(preferred_x));
            return before != caret_state(input);
        };

        let line_top = target_metrics.baseline - target_metrics.ascent;
        let line_bottom = target_metrics.baseline + target_metrics.descent;
        let target_point = Point::new(preferred_x, ((line_top + line_bottom) * 0.5) as f32);
        self.place_vertical_caret(input, &display_text, target_point, extend);
        true
    }

    /// Move line by line, keeping the column, until the caret reaches another
    /// paragraph, as Chromium's paragraph movement does
    /// (`SelectionModifier::NextParagraphPosition`): Ctrl+Down lands in the
    /// next paragraph's first line at the column, Ctrl+Up in the previous
    /// paragraph's last line, and in the first or last paragraph the caret
    /// reaches the text's start or end. Returns whether the caret or
    /// selection changed.
    ///
    /// The walk compares the retained line metrics with the paragraph's
    /// bounds and hit tests only the line it ends on, so passing a long
    /// wrapped paragraph costs a step per line, not a text conversion per
    /// line. A masked value hides its line breaks, so like paging it moves
    /// to the value's start or end; so does a single-line field.
    pub(crate) fn move_paragraph(
        &self,
        input: &mut TextInput,
        direction: VerticalDirection,
        extend: bool,
    ) -> bool {
        let before = caret_state(input);
        let display_text = input.display_text();
        let caret = CaretPosition {
            offset: input.display_caret().unwrap_or(0),
            affinity: input.caret_affinity(),
        };
        let preferred_x = input.preferred_x().unwrap_or_else(|| {
            self.local_caret_rect(caret, self.line_height * FALLBACK_CARET_LINE_FRACTION)
                .left
        });

        let target = if input.is_multiline() && !input.is_secret_masked() {
            let paragraph = input.paragraph_at(caret.offset);
            let bounds = utf8_range_to_utf16(&display_text, paragraph);

            // Lines move away from the caret's, so the walk ends at the text's
            // first or last line at the latest.
            line_at(&self.paragraph, &display_text, caret).and_then(|mut line| {
                loop {
                    line = direction.step(line)?;
                    let metrics = self.paragraph.get_line_metrics_at(line)?;

                    if metrics.start_index < bounds.start || metrics.start_index > bounds.end {
                        break Some(metrics);
                    }
                }
            })
        } else {
            None
        };

        if let Some(metrics) = target {
            let center = Self::line_center(&metrics);
            let point = Point::new(preferred_x, center as f32);
            self.place_vertical_caret(input, &display_text, point, extend);
        } else {
            let edge = direction.text_end(input);
            input.set_selection(if extend { input.anchor() } else { edge }, edge);
            input.set_preferred_x(Some(preferred_x));
        }

        before != caret_state(input)
    }

    /// Move by the backend's visible page extent, retaining the preferred horizontal
    /// coordinate. Use paragraph hit testing directly: the pointer hit-test path
    /// clamps to the current viewport and cannot reach the destination page.
    /// No layout or a completely clipped editor produces no movement.
    pub(crate) fn move_page(
        &self,
        input: &mut TextInput,
        direction: VerticalDirection,
        extend: bool,
        viewport: Option<Rect>,
    ) -> bool {
        if self.visible_text_height(viewport) <= 0.0 {
            return false;
        }

        let before = caret_state(input);

        // Paging from a selection without extending it starts at its start
        // for PageUp and its end for PageDown, as in Chromium
        // (`SelectionModifier::ModifyWithPageGranularity`); extending starts
        // at the focus.
        if !extend && input.has_selection() {
            let selection = input.selection_range();
            let origin = match direction {
                VerticalDirection::Up => selection.start,
                VerticalDirection::Down => selection.end,
            };
            input.set_caret(origin, false);
        }

        // Native page movement treats a field editor as a single line. A masked
        // field must also conceal its hidden paragraph and wrapping structure.
        if !input.is_multiline() || input.is_secret_masked() {
            let target = direction.text_end(input);
            input.set_selection(if extend { input.anchor() } else { target }, target);
            return before != caret_state(input);
        }

        let display_text = input.display_text();

        let caret = self.local_caret_rect(
            CaretPosition {
                offset: input.display_caret().unwrap_or(0),
                affinity: input.caret_affinity(),
            },
            self.line_height * FALLBACK_CARET_LINE_FRACTION,
        );

        let preferred_x = input.preferred_x().unwrap_or(caret.left);
        let distance = self.page_distance(input, direction, viewport);

        if distance == 0.0 {
            return false;
        }

        let Some(line) = line_at(
            &self.paragraph,
            &display_text,
            CaretPosition {
                offset: input.display_caret().unwrap_or(0),
                affinity: input.caret_affinity(),
            },
        ) else {
            return false;
        };

        // Whole shaped lines avoid directional rounding at a half-line boundary.
        // Glyph boxes are unsuitable here: emoji ink can extend above its line.
        if let Some(metrics) = self.page_line(line, distance) {
            let center = Self::line_center(&metrics);

            self.place_vertical_caret(
                input,
                &display_text,
                Point::new(preferred_x, center as f32),
                extend,
            );
        } else {
            let target = direction.text_end(input);
            input.set_selection(if extend { input.anchor() } else { target }, target);
            input.set_preferred_x(Some(preferred_x));
        }

        before != caret_state(input)
    }

    fn line_center(metrics: &LineMetrics) -> f64 {
        metrics.baseline + (metrics.descent - metrics.ascent) * 0.5
    }

    fn page_line(&self, current: usize, distance: f32) -> Option<LineMetrics> {
        let count = self.paragraph.line_number();
        let origin = Self::line_center(&self.paragraph.get_line_metrics_at(current)?);
        let target = origin + f64::from(distance);
        let first = Self::line_center(&self.paragraph.get_line_metrics_at(0)?);
        let last = Self::line_center(&self.paragraph.get_line_metrics_at(count.checked_sub(1)?)?);

        if target < first || target > last {
            return None;
        }

        // Locate the furthest whole line within one page in this direction.
        // Query retained metrics in O(log lines), without allocating a line list.
        // Dividing by the current line's height would fail when fallback fonts
        // make a short Latin line shorter than its neighboring emoji/CJK lines.
        let mut low = 0;
        let mut high = count;

        while low < high {
            let middle = low + (high - low) / 2;
            let center = Self::line_center(&self.paragraph.get_line_metrics_at(middle)?);

            if center < target || (distance > 0.0 && center == target) {
                low = middle + 1;
            } else {
                high = middle;
            }
        }

        let mut line = if distance < 0.0 {
            low
        } else {
            low.checked_sub(1)?
        };

        if line == current {
            line = if distance < 0.0 {
                line.checked_sub(1)?
            } else {
                line.checked_add(1)?
            };
        }

        self.paragraph.get_line_metrics_at(line)
    }

    fn visible_text_height(&self, viewport: Option<Rect>) -> f32 {
        if let Some(viewport) = viewport {
            if !self.text_bounds.intersects(viewport) {
                return 0.0;
            }

            // A page belongs to the viewport, not the portion currently occupied
            // by text. Subtracting padding while it is visible, then using the
            // full clip once it scrolls away, makes opposite pages asymmetric.
            return self.text_bounds.height().min(viewport.height()).max(0.0);
        }

        self.text_bounds.height().max(0.0)
    }

    /// The same logical distance used for page movement, for the containing
    /// viewport to preserve the caret's relative position. Single-line and
    /// masked fields only reveal their endpoint without scrolling the form.
    fn page_distance(
        &self,
        input: &TextInput,
        direction: VerticalDirection,
        viewport: Option<Rect>,
    ) -> f32 {
        if !input.is_multiline() || input.is_secret_masked() {
            return 0.0;
        }

        let height = edit_bindings::caret_page_distance(self.visible_text_height(viewport));

        match direction {
            VerticalDirection::Up => -height,
            VerticalDirection::Down => height,
        }
    }

    fn place_vertical_caret(
        &self,
        input: &mut TextInput,
        display_text: &str,
        point: Point,
        extend: bool,
    ) {
        // Blink resolves the destination column through the target inline
        // fragment, including its bidi hit adjustment, just as a click does.
        let hit = Hit::in_paragraph(
            &self.paragraph,
            display_text,
            point,
            false,
            if self.display_text == display_text && !input.is_secret_masked() {
                self.paragraph.boundaries()
            } else {
                None
            },
            |offset| input.display_to_text_index(offset),
        );
        let target_index = hit.caret;
        let anchor = if extend { input.anchor() } else { target_index };
        input.set_selection(anchor, target_index);
        input.set_preferred_x(Some(point.x));
        // Right of a wrapped line's end, the hit is upstream: the caret stays
        // at the end of that line rather than the start of the next.
        input.set_caret_affinity(hit.affinity);
    }

    pub(crate) fn move_to_line_boundary(
        &self,
        input: &mut TextInput,
        edge: LineEdge,
        extend: bool,
    ) -> bool {
        let Some((target_index, affinity)) = self.line_boundary_position(input, edge) else {
            return false;
        };
        let anchor = if extend { input.anchor() } else { target_index };
        input.set_selection(anchor, target_index);
        input.set_caret_affinity(affinity);
        true
    }

    /// Resolve one shaped line endpoint without changing selection or history.
    pub(crate) fn line_boundary(&self, input: &TextInput, edge: LineEdge) -> Option<usize> {
        self.line_boundary_position(input, edge)
            .map(|(index, _)| index)
    }

    /// A line endpoint and the caret's affinity there (see
    /// `geometry::line_edge`). Fields are edited, so a soft-wrapped line ends
    /// after the whitespace it wraps at.
    fn line_boundary_position(
        &self,
        input: &TextInput,
        edge: LineEdge,
    ) -> Option<(usize, Affinity)> {
        let display_text = input.display_text();
        let caret = CaretPosition {
            offset: input.display_caret().unwrap_or(0),
            affinity: input.caret_affinity(),
        };
        let line = line_at(&self.paragraph, &display_text, caret)?;
        let edge = line_edge(&self.paragraph, &display_text, line, edge, WrapSpace::Kept)?;

        Some((input.display_to_text_index(edge.offset), edge.affinity))
    }
}

/// What a movement can change about the caret: the selection's ends and
/// which line the caret belongs to at a soft wrap. A move that only switches
/// lines at the same offset changes where the caret is drawn and revealed,
/// so it counts as a change.
fn caret_state(input: &TextInput) -> (usize, Option<usize>, Affinity) {
    (
        input.anchor(),
        input.display_caret(),
        input.caret_affinity(),
    )
}

#[derive(Clone, Copy)]
pub struct TextInputHit {
    /// Where a caret placed at the pointer goes.
    pub text_index: usize,
    /// Which line that caret belongs to at a soft wrap (upstream right of a
    /// wrapped line's end).
    pub affinity: Affinity,
    /// Where the character under the pointer starts, which word selection
    /// picks the word by (see `text::hit_offsets`).
    pub character: usize,
}

#[cfg(test)]
mod tests {
    //! Page geometry against actual CPU-shaped Unicode lines, independent of
    //! platform key delivery. Fixtures use explicit clips and no native service.

    use crate::{
        FontContext,
        appearance::theme::{Appearance, FONT_SIZE_TEXT_BOX},
        graphics::{Rect, surfaces, text::FontMgr},
        text::editor::{
            EditCommand, Movement, SelectionAppearance, TextInputCaption, TextInputField,
            TextInputLayout, TextInputProps, VerticalDirection, controller_without_clipboard,
            draw_text_input,
        },
    };
    use std::slice;

    // Logical pixels: many identical Unicode lines fit horizontally. The clip
    // spans about three lines, well away from rounding between adjacent rows.
    const WIDTH: i32 = 500;
    const HEIGHT: i32 = 600;
    const LINE: &str = "abé🔒中 xyz";
    const COLUMN: &str = "abé";
    const ROWS: usize = 24;
    const PAGE_LINES: f32 = 3.75;

    #[track_caller]
    fn fixture(text: String, multiline: bool) -> (TextInputField<()>, TextInputLayout) {
        let mut field = TextInputField::new((), text, multiline);
        let mut surface = surfaces::raster_n32_premul((WIDTH, HEIGHT)).unwrap();

        let layout = draw_text_input(
            surface.canvas(),
            &FontContext::new(FontMgr::new()),
            &mut field.input,
            &Appearance::Dark.text_input_style(FONT_SIZE_TEXT_BOX),
            TextInputProps {
                caption: TextInputCaption::None,
                inline_preview: None,
                trailing_text: "",
                spin_buttons: None,
                suggestion_button: false,
                status: None,
                trailing_button_width: 0.0,
                outer_rect: Rect::from_wh(WIDTH as f32, HEIGHT as f32),
                selection: SelectionAppearance::new(true, true),
                focused: true,
                caret_visible: true,
            },
        );

        (field, layout)
    }

    fn index(row: usize) -> usize {
        row * (LINE.len() + 1) + COLUMN.len()
    }

    #[track_caller]
    fn clip(layout: &TextInputLayout) -> Rect {
        let first = layout.paragraph.get_line_metrics_at(0).unwrap();
        let next = layout.paragraph.get_line_metrics_at(1).unwrap();
        Rect::from_xywh(
            layout.text_bounds.left,
            layout.text_bounds.top,
            layout.text_bounds.width(),
            (next.baseline - first.baseline) as f32 * PAGE_LINES,
        )
    }

    #[test]
    fn caret_pages_use_the_supplied_height_and_preserve_unicode_columns_and_selection() {
        for extend in [false, true] {
            let original = vec![LINE; ROWS].join("\n");
            let (mut field, layout) = fixture(original.clone(), true);
            let viewport = clip(&layout);
            field.input.insert_text(" history");
            assert!(field.input.undo());
            field.input.set_caret(index(5), false);
            let mut controller = controller_without_clipboard();

            for (movement, row) in [
                (Movement::PageDown, 8),
                (Movement::PageDown, 11),
                (Movement::PageUp, 8),
                (Movement::PageUp, 5),
            ] {
                assert!(controller.apply_edit_command_with_viewport(
                    slice::from_mut(&mut field),
                    slice::from_ref(&layout),
                    EditCommand::Move { movement, extend },
                    Some(viewport)
                ));
                assert_eq!(field.input.display_caret(), Some(index(row)));

                assert_eq!(
                    field.input.anchor(),
                    if extend { index(5) } else { index(row) }
                );

                assert_eq!(field.input.text(), original);
            }

            assert!(
                field.input.redo(),
                "movement must preserve existing edit history"
            );

            assert_eq!(field.input.text(), original + " history");
        }
    }

    #[test]
    fn caret_page_extent_stays_stable_when_padding_scrolls_out_of_view() {
        let (_, mut layout) = fixture(vec![LINE; ROWS].join("\n"), true);
        let viewport = Rect::from_wh(WIDTH as f32, 100.0);

        assert_eq!(
            layout.visible_text_height(Some(viewport)),
            viewport.height()
        );

        layout.text_bounds.offset((0.0, -viewport.height()));

        assert_eq!(
            layout.visible_text_height(Some(viewport)),
            viewport.height()
        );

        layout.text_bounds.offset((0.0, -(HEIGHT as f32 * 2.0)));
        assert_eq!(layout.visible_text_height(Some(viewport)), 0.0);
    }

    #[test]
    fn caret_pages_restore_the_preferred_column_after_a_short_line() {
        let mut rows = vec![LINE; ROWS];
        rows[8] = "x";
        let (mut field, layout) = fixture(rows.join("\n"), true);
        let viewport = clip(&layout);
        let mut controller = controller_without_clipboard();
        field.input.set_caret(index(5), false);

        for _ in 0..2 {
            assert!(controller.apply_edit_command_with_viewport(
                slice::from_mut(&mut field),
                slice::from_ref(&layout),
                EditCommand::Move {
                    movement: Movement::PageDown,
                    extend: false
                },
                Some(viewport)
            ));
        }

        let target = rows[..11].iter().map(|row| row.len() + 1).sum::<usize>() + COLUMN.len();
        assert_eq!(field.input.display_caret(), Some(target));
    }

    #[test]
    fn caret_pages_clamp_endpoints_keep_preedit_and_require_focus_and_geometry() {
        let (mut field, layout) = fixture(vec![LINE; ROWS].join("\n"), true);
        let viewport = clip(&layout);
        let mut controller = controller_without_clipboard();

        let down = EditCommand::Move {
            movement: Movement::PageDown,
            extend: true,
        };

        let up = EditCommand::Move {
            movement: Movement::PageUp,
            extend: true,
        };

        field.input.set_caret(index(0), false);
        assert!(controller.apply_edit_command_with_viewport(
            slice::from_mut(&mut field),
            slice::from_ref(&layout),
            up,
            Some(viewport)
        ));
        assert_eq!(field.input.display_caret(), Some(0));
        assert_eq!(field.input.anchor(), index(0));
        assert!(!controller.apply_edit_command_with_viewport(
            slice::from_mut(&mut field),
            slice::from_ref(&layout),
            up,
            Some(viewport)
        ));
        field.input.set_caret(index(ROWS - 2), false);
        assert!(controller.apply_edit_command_with_viewport(
            slice::from_mut(&mut field),
            slice::from_ref(&layout),
            down,
            Some(viewport)
        ));
        assert_eq!(field.input.display_caret(), Some(field.input.text().len()));

        field.input.set_caret(index(5), false);
        assert!(!controller.apply_edit_command_with_viewport(
            slice::from_mut(&mut field),
            &[],
            down,
            Some(viewport)
        ));
        assert!(!controller.apply_edit_command_with_viewport(
            slice::from_mut(&mut field),
            slice::from_ref(&layout),
            down,
            Some(Rect::new_empty())
        ));
        field.input.set_preedit("한".into(), Some((0, 3)));
        assert!(!controller.apply_edit_command_with_viewport(
            slice::from_mut(&mut field),
            slice::from_ref(&layout),
            down,
            Some(viewport)
        ));
        assert!(field.input.has_active_preedit());
        assert_eq!(field.input.anchor(), index(5));
        field.input.clear_preedit();
        controller.set_focused_field(slice::from_mut(&mut field), None);
        assert!(!controller.apply_edit_command_with_viewport(
            slice::from_mut(&mut field),
            slice::from_ref(&layout),
            down,
            Some(viewport)
        ));
        assert_eq!(field.input.display_caret(), Some(index(5)));
    }

    #[test]
    fn a_page_that_only_changes_the_caret_s_line_is_a_change() {
        use crate::graphics::text::Affinity;

        // A mid-word wrap: one offset ends the first line and starts the
        // second. With a page one line tall and a column right of the first
        // line's end, PageUp from the second line's start lands on the same
        // offset at the first line's end. Nothing but the side changes, which
        // still moves the caret and must be redrawn and revealed.
        let (mut field, layout) = fixture("x".repeat(300), true);
        let wrap = layout.paragraph.get_line_metrics_at(1).unwrap().start_index;
        field.input.set_caret(wrap, false);
        field.input.set_preferred_x(Some(f32::MAX / 2.0));
        let spacing = layout.paragraph.get_line_metrics_at(1).unwrap().baseline
            - layout.paragraph.get_line_metrics_at(0).unwrap().baseline;
        let one_line = Rect::from_wh(WIDTH as f32, spacing as f32);

        assert!(layout.move_page(
            &mut field.input,
            VerticalDirection::Up,
            false,
            Some(one_line)
        ));
        assert_eq!(field.input.display_caret(), Some(wrap));
        assert_eq!(field.input.caret_affinity(), Affinity::Upstream);
    }

    #[test]
    fn single_line_and_masked_caret_pages_use_endpoints_without_exporting_structure() {
        for (multiline, masked) in [(false, false), (true, true)] {
            for extend in [false, true] {
                let text = if multiline {
                    "abé\n🔒中"
                } else {
                    "abé🔒中"
                };
                let (mut field, layout) = fixture(text.into(), multiline);
                field.input.set_secret(masked);
                field.input.set_caret(COLUMN.len(), false);
                let mut controller = controller_without_clipboard();

                for (movement, caret) in [(Movement::PageUp, 0), (Movement::PageDown, text.len())] {
                    assert!(controller.apply_edit_command(
                        slice::from_mut(&mut field),
                        slice::from_ref(&layout),
                        EditCommand::Move { movement, extend }
                    ));
                    assert_eq!(field.input.display_caret(), Some(caret));

                    assert_eq!(
                        field.input.anchor(),
                        if extend { COLUMN.len() } else { caret }
                    );

                    assert_eq!(
                        layout.page_distance(&field.input, VerticalDirection::Down, None),
                        0.0
                    );
                }
            }
        }
    }
}
