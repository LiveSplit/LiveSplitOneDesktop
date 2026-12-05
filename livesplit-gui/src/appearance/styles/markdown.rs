//! Caller-supplied Markdown typography and geometry, without theme or IO policy.

use crate::{
    appearance::styles::{LinkStyle, TextBlockStyle, TooltipStyle},
    graphics::Color,
};

#[derive(Clone)]
pub struct MarkdownStyle {
    pub body: TextBlockStyle,
    pub link: LinkStyle,
    pub tooltip: TooltipStyle,
    pub selection: Color,
    pub unfocused_selection: Color,
    /// Absolute logical-pixel sizes, indexed by the semantic heading level.
    pub heading_sizes: [f32; 6],
    pub code_background: Color,
    pub border: Color,
    pub code_families: &'static [&'static str],
    pub block_spacing: f32,
    pub indent: f32,
    pub list_indent: f32,
    pub marker_gap: f32,
    pub image_max_height: f32,
}

impl MarkdownStyle {
    /// Logical pixels between cell or code-block text and its filled background.
    pub(crate) const BLOCK_PADDING: f32 = 8.0;
    /// Thickness of thematic breaks and quotation bars in logical pixels.
    pub(crate) const RULE_THICKNESS: f32 = 1.0;
}
