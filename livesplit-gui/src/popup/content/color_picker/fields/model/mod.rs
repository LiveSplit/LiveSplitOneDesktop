//! Windowless color-channel notation, parsing and retained field drafts.
//!
//! Each field owns its channel and validity together, so metadata and validation
//! cannot drift from a parallel vector. Controllers, clipboard services, painting
//! and color publication stay outside. Callers preserve the mode's field order
//! and pass current color explicitly when parsing or synchronizing a draft.

use crate::{
    graphics::color::editing::{PickedColor, format_hex, parse_hex},
    text::editor::TextInputField,
    widgets::ColorPickerLabels,
};

#[cfg(test)]
mod tests;

// Byte channels, percentages and hue degrees use their existing display units.
const RGB_SCALE: f32 = 255.0;
const PERCENT_SCALE: f32 = 100.0;
pub(crate) const HUE_DEGREES: f32 = 360.0;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ColorPickerMode {
    Rgb,
    Hsv,
    Hex,
}

impl ColorPickerMode {
    pub(crate) fn next(self) -> Self {
        match self {
            Self::Rgb => Self::Hsv,
            Self::Hsv => Self::Hex,
            Self::Hex => Self::Rgb,
        }
    }

    fn channels(self) -> &'static [ColorChannel] {
        use ColorChannel::{Alpha, Blue, Green, Hex, Hue, Red, Saturation, Value};

        match self {
            Self::Rgb => &[Red, Green, Blue, Alpha],
            Self::Hsv => &[Hue, Saturation, Value, Alpha],
            Self::Hex => &[Hex, Alpha],
        }
    }

    pub(crate) fn input_count(self) -> usize {
        self.channels().len()
    }

    /// The position must be less than this mode's input count.
    pub(crate) fn input_caption(self, index: usize) -> &'static str {
        self.channels()[index].caption()
    }

    /// What the input at `index` is called for assistive technology, whose
    /// caption is only an abbreviation. The position must be less than this
    /// mode's input count.
    pub(crate) fn input_label(self, index: usize, labels: &ColorPickerLabels) -> &str {
        match self.channels()[index] {
            ColorChannel::Red => &labels.red,
            ColorChannel::Green => &labels.green,
            ColorChannel::Blue => &labels.blue,
            ColorChannel::Hue => &labels.hue,
            ColorChannel::Saturation => &labels.saturation,
            ColorChannel::Value => &labels.brightness,
            ColorChannel::Alpha => &labels.opacity,
            ColorChannel::Hex => &labels.hex,
        }
    }
}

#[derive(Clone, Copy)]
enum ColorChannel {
    Red,
    Green,
    Blue,
    Hue,
    Saturation,
    Value,
    Alpha,
    Hex,
}

impl ColorChannel {
    fn caption(self) -> &'static str {
        match self {
            Self::Red => "R",
            Self::Green => "G",
            Self::Blue => "B",
            Self::Hue => "H",
            Self::Saturation => "S",
            Self::Value => "V",
            Self::Alpha => "A",
            Self::Hex => "HEX",
        }
    }

    fn unit(self) -> &'static str {
        match self {
            Self::Hue => "°",
            Self::Saturation | Self::Value | Self::Alpha => "%",
            Self::Red | Self::Green | Self::Blue | Self::Hex => "",
        }
    }

    fn format(self, draft: PickedColor) -> String {
        let color = draft.color();
        match self {
            Self::Red => ((color.r * RGB_SCALE).round() as i32).to_string(),
            Self::Green => ((color.g * RGB_SCALE).round() as i32).to_string(),
            Self::Blue => ((color.b * RGB_SCALE).round() as i32).to_string(),
            Self::Alpha => ((color.a * PERCENT_SCALE).round() as i32).to_string(),
            Self::Hue => {
                let (h, _, _) = draft.hsv();
                (h.round() as i32).to_string()
            }
            Self::Saturation => {
                let (_, s, _) = draft.hsv();
                ((s * PERCENT_SCALE).round() as i32).to_string()
            }
            Self::Value => {
                let (_, _, v) = draft.hsv();
                ((v * PERCENT_SCALE).round() as i32).to_string()
            }
            Self::Hex => format_hex(color),
        }
    }

    fn parse(self, draft: PickedColor, text: &str) -> Option<PickedColor> {
        let color = draft.color();
        let (h, s, v) = draft.hsv();
        let text = text.trim();
        let text = text.strip_suffix(self.unit()).unwrap_or(text).trim_end();
        Some(match self {
            Self::Red => draft.with_color(color.with_rgb(
                parse_bounded_number(text, RGB_SCALE)? / RGB_SCALE,
                color.g,
                color.b,
            )),
            Self::Green => draft.with_color(color.with_rgb(
                color.r,
                parse_bounded_number(text, RGB_SCALE)? / RGB_SCALE,
                color.b,
            )),
            Self::Blue => draft.with_color(color.with_rgb(
                color.r,
                color.g,
                parse_bounded_number(text, RGB_SCALE)? / RGB_SCALE,
            )),
            Self::Alpha => draft.with_color(
                color.with_alpha(parse_bounded_number(text, PERCENT_SCALE)? / PERCENT_SCALE),
            ),
            Self::Hue => draft.with_hsv(parse_bounded_number(text, HUE_DEGREES)?, s, v),
            Self::Saturation => draft.with_hsv(
                h,
                parse_bounded_number(text, PERCENT_SCALE)? / PERCENT_SCALE,
                v,
            ),
            Self::Value => draft.with_hsv(
                h,
                s,
                parse_bounded_number(text, PERCENT_SCALE)? / PERCENT_SCALE,
            ),
            Self::Hex => {
                let (r, g, b) = parse_hex(text)?;
                draft.with_color(color.with_rgb(r, g, b))
            }
        })
    }
}

pub(crate) struct ColorInputData {
    channel: ColorChannel,
    invalid: bool,
    // Selection and IME notifications can arrive with unchanged text. A rounded
    // display value must never quantize the original color in that case.
    last_text: String,
}

impl ColorInputData {
    pub(crate) fn invalid(&self) -> bool {
        self.invalid
    }

    pub(crate) fn validation_error<'a>(&self, labels: &'a ColorPickerLabels) -> Option<&'a str> {
        self.invalid.then(|| match self.channel {
            ColorChannel::Red | ColorChannel::Green | ColorChannel::Blue => {
                labels.invalid_rgb.as_str()
            }
            ColorChannel::Hue => &labels.invalid_hue,
            ColorChannel::Saturation | ColorChannel::Value | ColorChannel::Alpha => {
                &labels.invalid_percentage
            }
            ColorChannel::Hex => &labels.invalid_hex,
        })
    }

    pub(crate) fn unit(&self) -> &'static str {
        self.channel.unit()
    }
}

pub(crate) struct ColorInputFields {
    mode: ColorPickerMode,
    fields: Vec<TextInputField<ColorInputData>>,
}

impl ColorInputFields {
    pub(crate) fn new(mode: ColorPickerMode, color: PickedColor) -> Self {
        let fields = mode
            .channels()
            .iter()
            .map(|&channel| {
                let text = channel.format(color);
                TextInputField::new(
                    ColorInputData {
                        channel,
                        invalid: false,
                        last_text: text.clone(),
                    },
                    text,
                    false,
                )
            })
            .collect();
        Self { mode, fields }
    }

    pub(crate) fn mode(&self) -> ColorPickerMode {
        self.mode
    }

    pub(crate) fn fields(&self) -> &[TextInputField<ColorInputData>] {
        &self.fields
    }

    pub(crate) fn fields_mut(&mut self) -> &mut [TextInputField<ColorInputData>] {
        &mut self.fields
    }

    /// Preserve the focused draft and its result from `parsed_edit`. Only
    /// other fields receive the formatted color and reset their validation.
    /// Replacing text follows the field's usual selection/history rules. The slice
    /// cannot be resized by consumers, so mode, channels and validity stay aligned.
    pub(crate) fn synchronize(&mut self, color: PickedColor, focused: Option<usize>) -> bool {
        let mut changed = false;

        for (index, field) in self.fields.iter_mut().enumerate() {
            if focused == Some(index) {
                continue;
            }

            let desired = field.data.channel.format(color);

            if field.input.text() != desired {
                field.input.select_all();
                field.input.replace_selection(&desired);
                changed = true;
            }

            field.data.last_text = desired;
            field.data.invalid = false;
        }

        changed
    }

    /// Parse the controller's focused position without publishing a color.
    /// Positions must index this mode's retained fields; publication and subsequent
    /// synchronization remain separate steps so the popup keeps their ordering.
    pub(crate) fn parsed_edit(&mut self, index: usize, color: PickedColor) -> Option<PickedColor> {
        let field = &mut self.fields[index];
        let text = field.input.text();
        if text == field.data.last_text {
            return (!field.data.invalid).then_some(color);
        }
        text.clone_into(&mut field.data.last_text);
        let parsed = field.data.channel.parse(color, text);
        field.data.invalid = parsed.is_none();
        parsed
    }
}

fn parse_bounded_number(text: &str, max: f32) -> Option<f32> {
    // Parse the complete floating-point spelling, including a sign or
    // exponent. The channel has already removed its own optional unit.
    // Decimal commas need normalization; ordinary input needs no allocation.
    let value: f32 = if text.contains(',') {
        text.replace(',', ".").parse().ok()?
    } else {
        text.parse().ok()?
    };
    (0.0..=max).contains(&value).then_some(value)
}
