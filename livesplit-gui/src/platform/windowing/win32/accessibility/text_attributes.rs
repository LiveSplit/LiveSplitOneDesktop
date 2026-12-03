//! Converts shared text attributes to the values consumed by UI Automation.
//! Mixed formatting and unavailable attributes carry the corresponding UIA
//! reserved object so clients can distinguish them from false or an empty name.
use accesskit::{Color, Role, TextAlign, TextDecorationStyle, VerticalOffset};
use accesskit_consumer::{NodeRef, TextRange};
use std::{borrow::Cow, ops::Range};
use windows::{
    Win32::{
        Globalization::{LOCALE_ALLOW_NEUTRAL_NAMES, LocaleNameToLCID},
        System::Variant::{VARIANT, VT_BOOL, VT_BSTR, VT_I4, VT_R8},
        UI::Accessibility::{self as uia, *},
    },
    core::{BSTR, HSTRING, Result},
};

pub(crate) fn culture(language: &str) -> Option<i32> {
    // SAFETY: The HSTRING supplies the terminated locale name for this call.
    let id = unsafe { LocaleNameToLCID(&HSTRING::from(language), LOCALE_ALLOW_NEUTRAL_NAMES) };
    (id != 0).then_some(id as i32)
}

/// UIA uses points at 72 per inch. Shaping and AccessKit use logical pixels
/// at 96 per inch, regardless of the window's monitor scaling.
const POINTS_PER_PIXEL: f64 = 72.0 / 96.0;

#[derive(Debug, PartialEq)]
enum Value<'a> {
    Int(i32),
    Number(f64),
    Bool(bool),
    Text(Cow<'a, str>),
    Unsupported,
}

impl Value<'_> {
    fn variant(self) -> Result<VARIANT> {
        Ok(match self {
            Self::Int(v) => v.into(),
            Self::Number(v) => v.into(),
            Self::Bool(v) => v.into(),
            Self::Text(v) => BSTR::from(v.as_ref()).into(),
            // SAFETY: UIA returns an owned reference to its reserved marker.
            Self::Unsupported => unsafe { UiaGetReservedNotSupportedValue() }?.into(),
        })
    }

    fn from_variant(v: &VARIANT) -> Option<Value<'static>> {
        // SAFETY: The VARIANT's tag is initialized by the caller. Only accept
        // scalar values. Coercing arbitrary COM objects could reenter the tree.
        Some(match unsafe { v.Anonymous.Anonymous.vt } {
            VT_I4 => Value::Int(i32::try_from(v).ok()?),
            VT_R8 => Value::Number(f64::try_from(v).ok()?),
            VT_BOOL => Value::Bool(bool::try_from(v).ok()?),
            VT_BSTR => Value::Text(Cow::Owned(BSTR::try_from(v).ok()?.to_string())),
            _ => return None,
        })
    }
}

fn color(v: Color) -> i32 {
    i32::from(v.red) | (i32::from(v.green) << 8) | (i32::from(v.blue) << 16)
}

fn style(v: TextDecorationStyle) -> i32 {
    match v {
        TextDecorationStyle::Solid => TextDecorationLineStyle_Single,
        TextDecorationStyle::Dotted => TextDecorationLineStyle_Dot,
        TextDecorationStyle::Dashed => TextDecorationLineStyle_Dash,
        TextDecorationStyle::Double => TextDecorationLineStyle_Double,
        TextDecorationStyle::Wavy => TextDecorationLineStyle_Wavy,
    }
    .0
}

const HEADINGS: [(UIA_HEADINGLEVEL_ID, UIA_STYLE_ID); 9] = [
    (HeadingLevel1, StyleId_Heading1),
    (HeadingLevel2, StyleId_Heading2),
    (HeadingLevel3, StyleId_Heading3),
    (HeadingLevel4, StyleId_Heading4),
    (HeadingLevel5, StyleId_Heading5),
    (HeadingLevel6, StyleId_Heading6),
    (HeadingLevel7, StyleId_Heading7),
    (HeadingLevel8, StyleId_Heading8),
    (HeadingLevel9, StyleId_Heading9),
];

fn heading(node: NodeRef<'_>) -> Option<(UIA_HEADINGLEVEL_ID, UIA_STYLE_ID)> {
    if node.role() != Role::Heading {
        return None;
    }
    HEADINGS.get(node.level()?.checked_sub(1)?).copied()
}

pub(crate) fn heading_level(node: NodeRef<'_>) -> i32 {
    heading(node)
        .map_or(HeadingLevel_None, |(level, _)| level)
        .0
}

fn run_value<'a>(n: NodeRef<'a>, id: UIA_TEXTATTRIBUTE_ID) -> Value<'a> {
    let v = match id {
        uia::UIA_CultureAttributeId => n.language().and_then(culture).map(Value::Int),
        uia::UIA_IsReadOnlyAttributeId => {
            // A document range can span editable fields and static text. The
            // enclosing field controls this attribute even when the caller
            // obtained the range from the surrounding document.
            let field = std::iter::successors(Some(n), |n| n.parent()).find(|n| n.is_text_input());
            Some(Value::Bool(field.unwrap_or(n).is_read_only_or_disabled()))
        }
        uia::UIA_FontNameAttributeId => n.font_family().map(|s| Value::Text(Cow::Borrowed(s))),
        uia::UIA_FontSizeAttributeId => n
            .font_size()
            .map(|v| Value::Number(f64::from(v) * POINTS_PER_PIXEL)),
        uia::UIA_FontWeightAttributeId => n.font_weight().map(|v| Value::Int(v as i32)),
        uia::UIA_IsItalicAttributeId => Some(Value::Bool(n.is_italic())),
        uia::UIA_BackgroundColorAttributeId => n.background_color().map(|v| Value::Int(color(v))),
        uia::UIA_ForegroundColorAttributeId => n.foreground_color().map(|v| Value::Int(color(v))),
        uia::UIA_UnderlineStyleAttributeId => Some(Value::Int(
            n.underline()
                .map_or(TextDecorationLineStyle_None.0, |d| style(d.style)),
        )),
        uia::UIA_UnderlineColorAttributeId => n.underline().map(|d| Value::Int(color(d.color))),
        uia::UIA_OverlineStyleAttributeId => Some(Value::Int(
            n.overline()
                .map_or(TextDecorationLineStyle_None.0, |d| style(d.style)),
        )),
        uia::UIA_OverlineColorAttributeId => n.overline().map(|d| Value::Int(color(d.color))),
        uia::UIA_StrikethroughStyleAttributeId => Some(Value::Int(
            n.strikethrough()
                .map_or(TextDecorationLineStyle_None.0, |d| style(d.style)),
        )),
        uia::UIA_StrikethroughColorAttributeId => {
            n.strikethrough().map(|d| Value::Int(color(d.color)))
        }
        uia::UIA_HorizontalTextAlignmentAttributeId => n.text_align().map(|a| {
            Value::Int(
                match a {
                    TextAlign::Left => HorizontalTextAlignment_Left,
                    TextAlign::Right => HorizontalTextAlignment_Right,
                    TextAlign::Center => HorizontalTextAlignment_Centered,
                    TextAlign::Justify => HorizontalTextAlignment_Justified,
                }
                .0,
            )
        }),
        uia::UIA_IsSubscriptAttributeId => Some(Value::Bool(
            n.vertical_offset() == Some(VerticalOffset::Subscript),
        )),
        uia::UIA_IsSuperscriptAttributeId => Some(Value::Bool(
            n.vertical_offset() == Some(VerticalOffset::Superscript),
        )),
        uia::UIA_StyleIdAttributeId => Some(Value::Int(
            std::iter::successors(Some(n), |n| n.parent())
                .find_map(heading)
                .map_or(StyleId_Normal, |(_, style)| style)
                .0,
        )),
        _ => None,
    };
    v.unwrap_or(Value::Unsupported)
}

pub(crate) fn value(range: &TextRange, id: UIA_TEXTATTRIBUTE_ID) -> Result<VARIANT> {
    if id == UIA_CaretPositionAttributeId {
        let p = range.start();
        let value = if !range.is_degenerate() {
            CaretPosition_Unknown
        } else if p.is_line_start() {
            CaretPosition_BeginningOfLine
        } else if p.is_line_end() {
            CaretPosition_EndOfLine
        } else {
            CaretPosition_Unknown
        };
        return Ok(value.0.into());
    }
    let mut first = None;
    let mut boundary = None;
    let mixed = range
        .traverse_text(|n, _| {
            // Chromium computes a paragraph break between the two nodes.
            // We materialize it for AccessKit's document offsets. It has no
            // authored font or heading of its own to mix into surrounding text.
            if n.data().is_line_breaking_object() {
                boundary = Some(*n);
                return None;
            }
            let v = run_value(*n, id);
            if first.as_ref().is_some_and(|first| *first != v) {
                return Some(());
            }
            first = Some(v);
            None
        })
        .is_some();
    if mixed {
        // SAFETY: UIA returns an owned reference to its reserved marker.
        return Ok(unsafe { UiaGetReservedMixedAttributeValue() }?.into());
    }
    first
        .or_else(|| boundary.map(|n| run_value(n, id)))
        .unwrap_or(Value::Unsupported)
        .variant()
}

/// Search contiguous runs inside the supplied endpoints. A backwards search
/// retains the last matching group. The returned offsets stay in the owner's
/// UTF-16 document, including when the query starts halfway into a run.
pub(crate) fn find(
    range: &TextRange,
    id: UIA_TEXTATTRIBUTE_ID,
    wanted: &VARIANT,
    backwards: bool,
) -> Option<Range<usize>> {
    let wanted = Value::from_variant(wanted)?;
    let mut offset = range.start().to_global_utf16_index();
    let mut found = None;
    let mut matching = false;
    range.traverse_text(|n, part| {
        let end = offset + part.encode_utf16().count();
        // FindAttribute in Chromium visits authored leaf ranges. A generated
        // newline contributes one UTF-16 position between matching leaves,
        // but cannot begin a match or extend its trailing endpoint.
        if n.data().is_line_breaking_object() {
            offset = end;
            return None;
        }
        let matches = run_value(*n, id) == wanted;
        if matches {
            if !matching {
                found = Some(offset..end);
            } else if let Some(span) = &mut found {
                span.end = end;
            }
        } else if matching && !backwards {
            return Some(());
        }
        matching = matches;
        offset = end;
        None
    });
    found
}
