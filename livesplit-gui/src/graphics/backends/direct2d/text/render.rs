//! COM objects DirectWrite calls back into while drawing a layout: the text
//! renderer, placeholder boxes and the run index that identifies a run's
//! style.
//!
//! DirectWrite reports a layout's glyph runs, underlines and inline objects
//! to an `IDWriteTextRenderer`. One stateless renderer serves every paragraph
//! of a font collection; each `Draw` call passes a [`DrawTarget`] as the
//! client drawing context, which either paints on a canvas or records the
//! runs for the paragraph's glyph queries. Every text range carries an
//! [`IRunIndex`] drawing effect naming the run whose style applies, because
//! DirectWrite reports underlines and strikethroughs without text positions.

use crate::graphics::{
    Canvas, Point,
    backends::direct2d::text::{
        TextStyle,
        paragraph::{GlyphRun, Run},
    },
    text::{FontEdging, TextDecoration},
};
use std::{cell::RefCell, ffi::c_void};
use windows::{
    Win32::{
        Foundation::E_INVALIDARG,
        Graphics::{
            Direct2D::{
                Common::D2D_RECT_F, D2D1_COLOR_BITMAP_GLYPH_SNAP_OPTION_DEFAULT,
                D2D1_TEXT_ANTIALIAS_MODE_ALIASED, ID2D1DeviceContext7,
            },
            DirectWrite::{
                DWRITE_BREAK_CONDITION, DWRITE_BREAK_CONDITION_NEUTRAL, DWRITE_FONT_METRICS,
                DWRITE_GLYPH_RUN, DWRITE_GLYPH_RUN_DESCRIPTION, DWRITE_INLINE_OBJECT_METRICS,
                DWRITE_MATRIX, DWRITE_MEASURING_MODE, DWRITE_OVERHANG_METRICS,
                DWRITE_STRIKETHROUGH, DWRITE_UNDERLINE, IDWriteInlineObject,
                IDWriteInlineObject_Impl, IDWritePixelSnapping_Impl, IDWriteTextRenderer,
                IDWriteTextRenderer_Impl,
            },
        },
    },
    core::{
        BOOL, IUnknown, IUnknown_Vtbl, IUnknownImpl, Interface, Ref, Result, implement, interface,
    },
};
use windows_numerics::Vector2;

/// Identifies the paragraph run a text range belongs to.
#[interface("5c0f4f8e-58f6-4b4e-9d0b-5f3c1a7e2b64")]
pub(crate) unsafe trait IRunIndex: IUnknown {
    fn index(&self) -> u32;
}

#[implement(IRunIndex)]
struct RunIndex(u32);

impl IRunIndex_Impl for RunIndex_Impl {
    unsafe fn index(&self) -> u32 {
        self.0
    }
}

/// The drawing effect marking text of run `index`.
pub(crate) fn run_effect(index: u32) -> IUnknown {
    let effect: IRunIndex = RunIndex(index).into();
    effect.cast().expect("every COM object implements IUnknown")
}

fn run_index(effect: &Ref<IUnknown>) -> Option<usize> {
    let effect = effect.as_ref()?.cast::<IRunIndex>().ok()?;
    // SAFETY: The effect is a live run index created by `run_effect`.
    Some(unsafe { effect.index() } as usize)
}

/// The style of the run `effect` names, else of the `inherited` run.
fn run_style<'a>(
    runs: &'a [Run],
    effect: &Ref<IUnknown>,
    inherited: Option<usize>,
) -> Option<&'a TextStyle> {
    let index = run_index(effect).or(inherited)?;
    runs.get(index).map(Run::style)
}

/// Moves the baselines DirectWrite reports onto the paragraph's own lines.
///
/// Layouts use DirectWrite's natural line heights, which follow the fonts
/// each line actually uses (fallback fonts included), and the paragraph then
/// rounds every line's height like SkParagraph (see the paragraph module).
/// A line's content therefore sits a little off where DirectWrite placed it,
/// by an amount that accumulates down the paragraph. This holds each line's
/// offset, keyed by DirectWrite's top of that line.
pub(crate) struct BaselineShifts(Vec<BaselineShift>);

struct BaselineShift {
    native_top: f32,
    offset: f32,
}

impl BaselineShifts {
    /// Shifts for lines given as DirectWrite's top and the offset of their
    /// baseline, in order.
    pub(crate) fn new(lines: impl IntoIterator<Item = (f32, f32)>) -> Self {
        Self(
            lines
                .into_iter()
                .map(|(native_top, offset)| BaselineShift { native_top, offset })
                .collect(),
        )
    }

    /// Where a baseline DirectWrite reports at `y`, relative to the layout's
    /// top, lies in the paragraph.
    fn baseline(&self, y: f32) -> f32 {
        y + self.0.get(self.line(y)).map_or(0.0, |line| line.offset)
    }

    /// The index of the line a baseline DirectWrite reports at `y`, relative
    /// to the layout's top, lies on.
    ///
    /// A baseline lies below its line's top, since every line has an ascent,
    /// and at most at its bottom, which is the next line's top: its line is
    /// the last one starting above it. DirectWrite's own lines are used, so a
    /// line that rounds to no height (a tiny font) still holds its baseline.
    /// Tops ascend, so a binary search finds it; DirectWrite reports a run per
    /// line or more, and a linear scan would make painting long text
    /// quadratic.
    fn line(&self, y: f32) -> usize {
        self.0
            .partition_point(|line| line.native_top < y)
            .saturating_sub(1)
    }
}

/// What a `Draw` call does with the runs DirectWrite reports.
pub(crate) enum DrawTarget<'a> {
    /// Paint on `canvas`. Run baselines are rounded within the paragraph,
    /// relative to `origin_y`, as SkParagraph rounds them when it builds its
    /// paint data; the paragraph's painted baseline query reports the same.
    Paint {
        canvas: &'a Canvas,
        origin_y: f32,
        /// The painting paragraph's runs, whose styles the run indices
        /// name. Borrowed rather than collected, so painting an unchanged
        /// paragraph allocates nothing.
        runs: &'a [Run],
        /// The run whose style applies to glyphs drawn without an effect.
        /// DirectWrite's ellipsis sign draws its glyphs that way; it is set
        /// while an inline object draws on behalf of a run.
        inherited: Option<usize>,
        baselines: &'a BaselineShifts,
    },
    /// Record every glyph run for analysis, drawn at the layout's origin.
    Collect {
        runs: &'a RefCell<Vec<GlyphRun>>,
        baselines: &'a BaselineShifts,
        /// Whether an inline object (the ellipsis sign) draws these runs.
        /// Their text positions are in the object's own text, not the
        /// paragraph's.
        inline_object: bool,
    },
}

impl DrawTarget<'_> {
    /// The client drawing context pointer for `IDWriteTextLayout::Draw`.
    pub(crate) fn as_context(&self) -> *const c_void {
        (self as *const Self).cast()
    }

    /// # Safety
    /// `context` must come from [`DrawTarget::as_context`] on a target that is
    /// alive for the returned borrow, which holds during the `Draw` call
    /// DirectWrite makes the callback from.
    unsafe fn from_context<'a>(context: *const c_void) -> Result<&'a Self> {
        // SAFETY: Guaranteed by the caller.
        unsafe { context.cast::<Self>().as_ref() }.ok_or_else(|| E_INVALIDARG.into())
    }

    /// Where a baseline DirectWrite reports at `y` lies on this target.
    fn baseline(&self, y: f32) -> f32 {
        match self {
            Self::Paint {
                origin_y,
                baselines,
                ..
            } => origin_y + baselines.baseline(y - origin_y),
            Self::Collect { baselines, .. } => baselines.baseline(y),
        }
    }
}

/// The rounded baseline Skia paints a run at, given its layout baseline.
pub(crate) fn painted_baseline(origin_y: f32, baseline_y: f32) -> f32 {
    origin_y + (baseline_y - origin_y).round()
}

#[implement(IDWriteTextRenderer)]
struct Renderer;

/// The renderer shared by a collection's paragraphs.
pub(crate) fn renderer() -> IDWriteTextRenderer {
    Renderer.into()
}

impl IDWritePixelSnapping_Impl for Renderer_Impl {
    fn IsPixelSnappingDisabled(&self, _context: *const c_void) -> Result<BOOL> {
        // Baselines are rounded like Skia's instead (see `DrawTarget`).
        Ok(true.into())
    }

    fn GetCurrentTransform(
        &self,
        _context: *const c_void,
        transform: *mut DWRITE_MATRIX,
    ) -> Result<()> {
        // SAFETY: DirectWrite passes a valid out pointer.
        unsafe {
            transform.write(DWRITE_MATRIX {
                m11: 1.0,
                m12: 0.0,
                m21: 0.0,
                m22: 1.0,
                dx: 0.0,
                dy: 0.0,
            });
        }
        Ok(())
    }

    fn GetPixelsPerDip(&self, _context: *const c_void) -> Result<f32> {
        Ok(1.0)
    }
}

impl IDWriteTextRenderer_Impl for Renderer_Impl {
    fn DrawGlyphRun(
        &self,
        context: *const c_void,
        baseline_x: f32,
        baseline_y: f32,
        measuring_mode: DWRITE_MEASURING_MODE,
        glyph_run: *const DWRITE_GLYPH_RUN,
        description: *const DWRITE_GLYPH_RUN_DESCRIPTION,
        effect: Ref<IUnknown>,
    ) -> Result<()> {
        // SAFETY: DirectWrite calls back during `Draw` with our context.
        let target = unsafe { DrawTarget::from_context(context)? };
        // SAFETY: DirectWrite passes valid run and description pointers for
        // the duration of the callback.
        let (run, description) = unsafe { (&*glyph_run, &*description) };
        let native_baseline_y = baseline_y;
        let baseline_y = target.baseline(baseline_y);

        match target {
            DrawTarget::Collect {
                runs,
                baselines,
                inline_object,
            } => {
                let start = description.textPosition;
                runs.borrow_mut().push(GlyphRun::copy(
                    run,
                    (!inline_object).then(|| start..start + description.stringLength),
                    baselines.line(native_baseline_y),
                    Point::new(baseline_x, baseline_y),
                ));
            }
            DrawTarget::Paint {
                canvas,
                origin_y,
                runs,
                inherited,
                ..
            } => {
                let Some(style) = run_style(runs, &effect, *inherited) else {
                    return Ok(());
                };
                let origin = glyph_origin(canvas, *origin_y, baseline_x, baseline_y);
                paint_glyph_run(
                    canvas,
                    style,
                    Vector2 {
                        X: origin.x,
                        Y: origin.y,
                    },
                    run,
                    description,
                    measuring_mode,
                );
            }
        }

        Ok(())
    }

    fn DrawUnderline(
        &self,
        context: *const c_void,
        baseline_x: f32,
        baseline_y: f32,
        underline: *const DWRITE_UNDERLINE,
        effect: Ref<IUnknown>,
    ) -> Result<()> {
        // SAFETY: As in `DrawGlyphRun`.
        let (target, line) = unsafe { (DrawTarget::from_context(context)?, &*underline) };
        fill_line(
            target,
            &effect,
            baseline_x,
            baseline_y,
            line.width,
            line.offset,
            line.thickness,
        );
        Ok(())
    }

    fn DrawStrikethrough(
        &self,
        context: *const c_void,
        baseline_x: f32,
        baseline_y: f32,
        strikethrough: *const DWRITE_STRIKETHROUGH,
        effect: Ref<IUnknown>,
    ) -> Result<()> {
        // SAFETY: As in `DrawGlyphRun`.
        let (target, line) = unsafe { (DrawTarget::from_context(context)?, &*strikethrough) };
        fill_line(
            target,
            &effect,
            baseline_x,
            baseline_y,
            line.width,
            line.offset,
            line.thickness,
        );
        Ok(())
    }

    fn DrawInlineObject(
        &self,
        context: *const c_void,
        x: f32,
        y: f32,
        object: Ref<IDWriteInlineObject>,
        sideways: BOOL,
        right_to_left: BOOL,
        effect: Ref<IUnknown>,
    ) -> Result<()> {
        // Inline objects draw themselves through the renderer. That is how
        // DirectWrite's ellipsis trimming sign reaches DrawGlyphRun (with the
        // trimmed run's effect, so it takes that run's paint); placeholder
        // boxes draw nothing, leaving their space to their owners.
        let Some(object) = object.as_ref() else {
            return Ok(());
        };

        // SAFETY: DirectWrite calls back during `Draw` with our context.
        let target = unsafe { DrawTarget::from_context(context)? };
        // The sign draws its glyphs without an effect; let them inherit the
        // style of the run the object stands in. Its position stays as
        // DirectWrite placed it: the glyphs it draws move with their baseline.
        let nested = match target {
            DrawTarget::Paint {
                canvas,
                origin_y,
                runs,
                inherited,
                baselines,
            } => Some(DrawTarget::Paint {
                canvas,
                origin_y: *origin_y,
                runs,
                inherited: run_index(&effect).or(*inherited),
                baselines,
            }),
            DrawTarget::Collect {
                runs, baselines, ..
            } => Some(DrawTarget::Collect {
                runs,
                baselines,
                inline_object: true,
            }),
        };
        let context = nested.as_ref().map_or(context, DrawTarget::as_context);

        let renderer: IDWriteTextRenderer = self.to_interface();
        // SAFETY: The context (ours, or the nested target that outlives this
        // synchronous call) and the effect stay valid while the object draws.
        unsafe {
            object.Draw(
                Some(context),
                &renderer,
                x,
                y,
                sideways.as_bool(),
                right_to_left.as_bool(),
                effect.as_ref(),
            )
        }
    }
}

fn paint_glyph_run(
    canvas: &Canvas,
    style: &TextStyle,
    origin: Vector2,
    run: &DWRITE_GLYPH_RUN,
    description: &DWRITE_GLYPH_RUN_DESCRIPTION,
    measuring_mode: DWRITE_MEASURING_MODE,
) {
    let Some(brush) = canvas.begin_text(&style.paint()) else {
        return;
    };

    let context = canvas.context();
    let aliased = style.edging == FontEdging::Alias;
    // SAFETY: The canvas prepared an open session; the run and description
    // are valid for this callback and the brush belongs to the context.
    unsafe {
        if aliased {
            context.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_ALIASED);
        }

        // Color fonts (emoji) need the color-aware call; it draws monochrome
        // glyphs like DrawGlyphRun. Contexts without it (older Windows) draw
        // color glyphs in the text's color instead.
        match context.cast::<ID2D1DeviceContext7>() {
            Ok(color) => color.DrawGlyphRunWithColorSupport(
                origin,
                run,
                Some(description),
                &brush,
                None,
                0,
                measuring_mode,
                D2D1_COLOR_BITMAP_GLYPH_SNAP_OPTION_DEFAULT,
            ),
            Err(_) => context.DrawGlyphRun(origin, run, Some(description), &brush, measuring_mode),
        }

        if aliased {
            context.SetTextAntialiasMode(canvas.text_antialias_mode());
        }
    }

    if style.decoration.contains(TextDecoration::OVERLINE) {
        paint_overline(canvas, style, origin, run);
    }
}

/// DirectWrite has no overline, so draw one at the font's ascent with its
/// underline thickness, where Skia draws it.
fn paint_overline(canvas: &Canvas, style: &TextStyle, origin: Vector2, run: &DWRITE_GLYPH_RUN) {
    let Some(face) = run.fontFace.as_ref() else {
        return;
    };

    let mut metrics = DWRITE_FONT_METRICS::default();
    // SAFETY: The face is live for the callback.
    unsafe { face.GetMetrics(&mut metrics) };
    let scale = run.fontEmSize / f32::from(metrics.designUnitsPerEm.max(1));
    // SAFETY: The run's arrays hold `glyphCount` entries.
    let width: f32 = if run.glyphAdvances.is_null() {
        0.0
    } else {
        unsafe { std::slice::from_raw_parts(run.glyphAdvances, run.glyphCount as usize) }
            .iter()
            .sum()
    };
    let top = origin.Y - f32::from(metrics.ascent) * scale;
    let thickness = f32::from(metrics.underlineThickness) * scale;
    fill(canvas, style, origin.X, top, width, thickness);
}

fn fill_line(
    target: &DrawTarget<'_>,
    effect: &Ref<IUnknown>,
    x: f32,
    baseline_y: f32,
    width: f32,
    offset: f32,
    thickness: f32,
) {
    let DrawTarget::Paint {
        canvas,
        origin_y,
        runs,
        inherited,
        ..
    } = target
    else {
        return;
    };

    let Some(style) = run_style(runs, effect, *inherited) else {
        return;
    };

    // Lines follow their run's snapped baseline, so they stay where the
    // glyphs above them were painted.
    let origin = glyph_origin(canvas, *origin_y, x, target.baseline(baseline_y));
    fill(canvas, style, origin.x, origin.y + offset, width, thickness);
}

/// Where a run whose layout baseline starts at (`x`, `baseline_y`) is
/// painted: rounded within the paragraph like SkParagraph's runs, then
/// snapped to whole device pixels (see `Canvas::snap_to_device_pixels`).
fn glyph_origin(canvas: &Canvas, origin_y: f32, x: f32, baseline_y: f32) -> Point {
    canvas.snap_to_device_pixels(Point::new(x, painted_baseline(origin_y, baseline_y)))
}

fn fill(canvas: &Canvas, style: &TextStyle, x: f32, y: f32, width: f32, height: f32) {
    let Some(brush) = canvas.begin_text(&style.paint()) else {
        return;
    };

    let rect = D2D_RECT_F {
        left: x,
        top: y,
        right: x + width,
        bottom: y + height,
    };
    // SAFETY: The canvas prepared an open session; the brush is its own.
    unsafe { canvas.context().FillRectangle(&rect, &brush) };
}

/// A placeholder's reserved box.
#[implement(IDWriteInlineObject)]
pub(crate) struct InlineBox(pub(crate) DWRITE_INLINE_OBJECT_METRICS);

impl IDWriteInlineObject_Impl for InlineBox_Impl {
    fn Draw(
        &self,
        _context: *const c_void,
        _renderer: Ref<IDWriteTextRenderer>,
        _x: f32,
        _y: f32,
        _sideways: BOOL,
        _right_to_left: BOOL,
        _effect: Ref<IUnknown>,
    ) -> Result<()> {
        Ok(())
    }

    fn GetMetrics(&self) -> Result<DWRITE_INLINE_OBJECT_METRICS> {
        Ok(self.0)
    }

    fn GetOverhangMetrics(&self) -> Result<DWRITE_OVERHANG_METRICS> {
        Ok(DWRITE_OVERHANG_METRICS::default())
    }

    fn GetBreakConditions(
        &self,
        before: *mut DWRITE_BREAK_CONDITION,
        after: *mut DWRITE_BREAK_CONDITION,
    ) -> Result<()> {
        // SAFETY: DirectWrite passes valid out pointers.
        unsafe {
            before.write(DWRITE_BREAK_CONDITION_NEUTRAL);
            after.write(DWRITE_BREAK_CONDITION_NEUTRAL);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::graphics::backends::direct2d::text::render::BaselineShifts;

    #[test]
    fn baselines_move_with_the_line_they_lie_on() {
        // Lines start 0, 17 and 51 units down in DirectWrite's layout.
        let shifts = BaselineShifts::new([(0.0, 0.25), (17.0, 0.5), (51.0, 1.0)]);
        // A baseline at a line's bottom (a line without descent) belongs to
        // that line, though the next line starts there.
        for (y, offset) in [
            (13.0, 0.25),
            (17.0, 0.25),
            (17.5, 0.5),
            (51.0, 0.5),
            (60.0, 1.0),
            (500.0, 1.0),
            (-3.0, 0.25),
        ] {
            assert_eq!(shifts.baseline(y), y + offset, "baseline at {y}");
        }
        assert_eq!(BaselineShifts::new([]).baseline(4.0), 4.0);
    }
}
