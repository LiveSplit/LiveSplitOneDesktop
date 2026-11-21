//! Backend-independent paint descriptions: color, fill or stroke, antialiasing,
//! an optional gradient and a blend mode.
//!
//! A [`Paint`] is a plain value; drawing converts it to the backend's native
//! paint/brush at the call. Defaults match the Skia paint the GUI was written
//! against (opaque black, aliased fill, zero-width "hairline" stroke, butt caps,
//! miter joins, source-over) so callers that only set a color keep their exact
//! pixels. Gradients keep their stops inline: drawing a control must not
//! allocate per frame just to describe its background.

use crate::graphics::{Color, Color4f, Point};

/// Whether geometry is filled, outlined, or both.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Style {
    #[default]
    Fill,
    Stroke,
    StrokeAndFill,
}

/// How open stroke ends are drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Cap {
    #[default]
    Butt,
    Round,
    Square,
}

/// How stroke segments meet at corners.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Join {
    #[default]
    Miter,
    Round,
    Bevel,
}

/// How a drawing combines with the pixels already on the canvas. Only the
/// modes the GUI uses are modelled, so every backend can honor all of them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum BlendMode {
    /// Ordinary alpha compositing.
    #[default]
    SrcOver,
    /// Multiply each destination channel by the source channel, including
    /// alpha; used to darken an already painted background image.
    Modulate,
}

/// The largest number of stops a gradient may have. The GUI uses two; the
/// headroom only exists so a new gradient does not need a format change.
pub const MAX_GRADIENT_STOPS: usize = 8;

/// A color at a position along a gradient, in `0..=1`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GradientStop {
    pub color: Color4f,
    pub position: f32,
}

/// A linear gradient between two points, clamped beyond its ends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LinearGradient {
    start: Point,
    end: Point,
    stops: [GradientStop; MAX_GRADIENT_STOPS],
    len: usize,
    evenly_spaced: bool,
}

impl LinearGradient {
    pub fn start(&self) -> Point {
        self.start
    }

    pub fn end(&self) -> Point {
        self.end
    }

    pub fn stops(&self) -> &[GradientStop] {
        &self.stops[..self.len]
    }

    /// Whether the caller left the stop positions to the gradient. The stops
    /// still carry the computed even positions; backends that special-case
    /// even spacing may use it to keep their exact interpolation.
    pub fn is_evenly_spaced(&self) -> bool {
        self.evenly_spaced
    }
}

/// What fills the painted area instead of the paint's solid color.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shader {
    LinearGradient(LinearGradient),
}

impl Shader {
    /// A clamped linear gradient from `endpoints.0` to `endpoints.1`.
    ///
    /// Without `positions`, stops are spaced evenly. Returns `None`, so the
    /// caller draws nothing, when there are no colors or more than
    /// [`MAX_GRADIENT_STOPS`], the positions do not match the colors, or an
    /// endpoint is not finite. This matches Skia, which refuses the same input.
    pub fn linear_gradient(
        endpoints: (Point, Point),
        colors: &[Color4f],
        positions: Option<&[f32]>,
    ) -> Option<Self> {
        let (start, end) = endpoints;
        if colors.is_empty()
            || colors.len() > MAX_GRADIENT_STOPS
            || positions.is_some_and(|positions| positions.len() != colors.len())
            || ![start.x, start.y, end.x, end.y]
                .iter()
                .all(|value| value.is_finite())
        {
            return None;
        }

        let mut stops = [GradientStop::default(); MAX_GRADIENT_STOPS];
        let last = (colors.len() - 1).max(1) as f32;
        for (index, (stop, &color)) in stops.iter_mut().zip(colors).enumerate() {
            *stop = GradientStop {
                color,
                position: positions.map_or(index as f32 / last, |positions| positions[index]),
            };
        }

        Some(Self::LinearGradient(LinearGradient {
            start,
            end,
            stops,
            len: colors.len(),
            evenly_spaced: positions.is_none(),
        }))
    }
}

/// How to draw geometry or text.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Paint {
    color: Color4f,
    style: Style,
    stroke_width: f32,
    stroke_cap: Cap,
    stroke_join: Join,
    anti_alias: bool,
    shader: Option<Shader>,
    blend_mode: BlendMode,
}

impl Default for Paint {
    fn default() -> Self {
        Self {
            color: Color4f::BLACK,
            style: Style::Fill,
            stroke_width: 0.0,
            stroke_cap: Cap::Butt,
            stroke_join: Join::Miter,
            anti_alias: false,
            shader: None,
            blend_mode: BlendMode::SrcOver,
        }
    }
}

impl Paint {
    /// Maximum miter length in units of half the stroke width. Matches Skia's
    /// default and bounds sharp corners when computing damage without stroking.
    pub const MITER_LIMIT: f32 = 4.0;

    pub fn color4f(&self) -> Color4f {
        self.color
    }

    /// The color rounded to 8-bit channels.
    pub fn color(&self) -> Color {
        self.color.to_color()
    }

    pub fn set_color(&mut self, color: impl Into<Color>) -> &mut Self {
        self.color = Color4f::from(color.into());
        self
    }

    pub fn set_color4f(&mut self, color: impl Into<Color4f>) -> &mut Self {
        self.color = color.into();
        self
    }

    /// Replace only the alpha, clamped to `0..=1`.
    pub fn set_alpha_f(&mut self, alpha: f32) -> &mut Self {
        self.color.a = alpha.clamp(0.0, 1.0);
        self
    }

    pub fn style(&self) -> Style {
        self.style
    }

    pub fn set_style(&mut self, style: Style) -> &mut Self {
        self.style = style;
        self
    }

    pub fn stroke_width(&self) -> f32 {
        self.stroke_width
    }

    /// Zero means a hairline: one device pixel wide whatever the transform.
    /// Negative widths are ignored, as in Skia.
    pub fn set_stroke_width(&mut self, width: f32) -> &mut Self {
        if width >= 0.0 {
            self.stroke_width = width;
        }
        self
    }

    pub fn stroke_cap(&self) -> Cap {
        self.stroke_cap
    }

    pub fn set_stroke_cap(&mut self, cap: Cap) -> &mut Self {
        self.stroke_cap = cap;
        self
    }

    pub fn stroke_join(&self) -> Join {
        self.stroke_join
    }

    pub fn set_stroke_join(&mut self, join: Join) -> &mut Self {
        self.stroke_join = join;
        self
    }

    pub fn is_anti_alias(&self) -> bool {
        self.anti_alias
    }

    pub fn set_anti_alias(&mut self, anti_alias: bool) -> &mut Self {
        self.anti_alias = anti_alias;
        self
    }

    pub fn shader(&self) -> Option<&Shader> {
        self.shader.as_ref()
    }

    pub fn set_shader(&mut self, shader: impl Into<Option<Shader>>) -> &mut Self {
        self.shader = shader.into();
        self
    }

    pub fn blend_mode(&self) -> BlendMode {
        self.blend_mode
    }

    pub fn set_blend_mode(&mut self, mode: BlendMode) -> &mut Self {
        self.blend_mode = mode;
        self
    }
}

/// How an image is sampled when it is drawn at another size.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Sampling {
    /// The nearest source pixel; matches Skia's default sampling.
    #[default]
    Nearest,
    /// Bilinear filtering at the source resolution.
    Linear,
    /// Bilinear filtering between the two nearest mipmap levels, so an image
    /// drawn smaller averages its detail instead of skipping most of it.
    /// Images need no precomputed levels for this: Skia builds and caches
    /// them on demand, and Direct2D prefilters reductions itself. Images
    /// shown in the UI are drawn this way, so they all scale alike.
    LinearMipmapLinear,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gradients_space_stops_evenly_and_reject_invalid_input() {
        let colors = [Color4f::BLACK, Color4f::WHITE, Color4f::BLACK];
        let Some(Shader::LinearGradient(gradient)) =
            Shader::linear_gradient((Point::new(0.0, 0.0), Point::new(0.0, 1.0)), &colors, None)
        else {
            panic!("three finite stops form a gradient");
        };
        let positions: Vec<_> = gradient.stops().iter().map(|stop| stop.position).collect();
        assert_eq!(positions, [0.0, 0.5, 1.0]);

        assert!(Shader::linear_gradient((Point::default(), Point::default()), &[], None).is_none());
        assert!(
            Shader::linear_gradient((Point::default(), Point::new(f32::NAN, 0.0)), &colors, None)
                .is_none()
        );
    }

    #[test]
    fn paints_default_to_opaque_black_aliased_hairline_fills() {
        let paint = Paint::default();
        assert_eq!(paint.color(), Color::BLACK);
        assert!(!paint.is_anti_alias());
        assert_eq!(paint.style(), Style::Fill);
        assert_eq!(paint.stroke_width(), 0.0);
    }
}
