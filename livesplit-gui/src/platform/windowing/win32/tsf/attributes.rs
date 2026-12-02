//! Reads an IME's display-attribute runs using the read cookie supplied by
//! OnEndEdit. Native ranges stay in document-relative UTF-16 until the field
//! projects the completed grant. A missing provider affects decoration only.

use crate::{
    graphics::Color,
    text::{
        boundaries::walk_to_utf16,
        editor::composition::{Clause, ClauseStyle, Underline},
    },
};
use std::{cell::OnceCell, ops::Range};
use windows::{
    Win32::{
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
        UI::TextServices::*,
    },
    core::{Interface, Result},
};
use windows_sys::Win32::Graphics::Gdi::GetSysColor;

// A TSF composition has a thin solid underline even when the processor
// registers no display attribute. Chromium uses the default ImeTextSpan for
// these ranges in TSFTextStore::GetCompositionStatus.
const DEFAULT_STYLE: ClauseStyle = ClauseStyle {
    underline: Underline::Solid,
    bold: false,
    target: false,
    text: None,
    background: None,
    line: None,
};

/// An attributed range in the TSF document, including its composition offset.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Run {
    pub(crate) range: Range<i32>,
    pub(crate) style: ClauseStyle,
}

/// Project sorted ACP ranges once, before painting. Keep the actual UTF-16
/// position reached by the walk: attribute boundaries can bisect a surrogate,
/// even though the field can only apply a style at scalar boundaries.
pub(crate) fn project(
    runs: &[Run],
    span: Range<i32>,
    text: &str,
    interim: Option<Range<i32>>,
) -> Vec<Clause> {
    let mut clauses = Vec::with_capacity(runs.len().max(usize::from(!text.is_empty())));
    let mut position = (0, 0);
    for run in runs {
        let start = run.range.start.max(span.start);
        let end = run.range.end.min(span.end);
        if start >= end {
            continue;
        }
        let begin = walk_to_utf16(text, position, (start - span.start) as usize);
        position = walk_to_utf16(text, begin, (end - span.start) as usize);
        if begin.0 < position.0 {
            clauses.push(Clause {
                range: begin.0..position.0,
                // Blink draws the interim character selected by a processor
                // with a solid underline regardless of its registered pattern.
                style: ClauseStyle {
                    underline: if interim.as_ref() == Some(&run.range) {
                        Underline::Solid
                    } else {
                        run.style.underline
                    },
                    ..run.style
                },
            });
        }
    }
    // A provider can report only an outlying interval, or one that collapses
    // inside a surrogate. The remaining composition still has a default line.
    if clauses.is_empty() && !text.is_empty() {
        clauses.push(Clause {
            range: 0..text.len(),
            style: DEFAULT_STYLE,
        });
    }
    clauses
}

pub(crate) trait Resolver {
    /// An atom belongs to the provider that created it. An unavailable
    /// provider leaves this run to the field's ordinary preedit styling.
    fn resolve(&self, atom: u32) -> Result<Option<TF_DISPLAYATTRIBUTE>>;
}

/// Share the apartment's service managers across fields. Plain typing never
/// needs to instantiate them. Read the actual attributes on each edit because
/// the user or processor can change a registered style.
#[derive(Default)]
pub(crate) struct DisplayAttributes {
    managers: OnceCell<(ITfCategoryMgr, ITfDisplayAttributeMgr)>,
}

impl Resolver for DisplayAttributes {
    fn resolve(&self, atom: u32) -> Result<Option<TF_DISPLAYATTRIBUTE>> {
        // SAFETY: Both in-process services and the provider's returned interface
        // live on the document STA. The optional CLSID output is unused.
        unsafe {
            let (category, display) = match self.managers.get() {
                Some(managers) => managers,
                None => {
                    let category =
                        CoCreateInstance(&CLSID_TF_CategoryMgr, None, CLSCTX_INPROC_SERVER)?;
                    let display = CoCreateInstance(
                        &CLSID_TF_DisplayAttributeMgr,
                        None,
                        CLSCTX_INPROC_SERVER,
                    )?;
                    self.managers.get_or_init(|| (category, display))
                }
            };
            let guid = category.GetGUID(atom)?;
            let mut info = None;
            display.GetDisplayAttributeInfo(&guid, &mut info, std::ptr::null_mut())?;
            let Some(info) = info else { return Ok(None) };
            let mut attr = TF_DISPLAYATTRIBUTE::default();
            info.GetAttributeInfo(&mut attr)?;
            Ok(Some(attr))
        }
    }
}

fn color(value: TF_DA_COLOR) -> Option<Color> {
    // SAFETY: The TSF color discriminant selects the active union member.
    // GetSysColor reads the user's current palette for an indexed color.
    let colorref = unsafe {
        match value.r#type {
            TF_CT_COLORREF => value.Anonymous.cr.0,
            TF_CT_SYSCOLOR => GetSysColor(value.Anonymous.nIndex),
            _ => return None,
        }
    };
    let [red, green, blue, _] = colorref.to_le_bytes();
    Some(Color::from_rgb(red, green, blue))
}

fn style(attr: TF_DISPLAYATTRIBUTE) -> ClauseStyle {
    ClauseStyle {
        target: matches!(
            attr.bAttr,
            TF_ATTR_TARGET_CONVERTED | TF_ATTR_TARGET_NOTCONVERTED
        ),
        underline: match attr.lsStyle {
            TF_LS_NONE => Underline::None,
            TF_LS_DOT => Underline::Dot,
            TF_LS_DASH => Underline::Dash,
            TF_LS_SQUIGGLE => Underline::Wave,
            _ => Underline::Solid,
        },
        bold: attr.fBoldLine.as_bool(),
        text: color(attr.crText),
        background: color(attr.crBk),
        line: color(attr.crLine),
    }
}

pub(crate) fn read(
    context: &ITfContext,
    cookie: u32,
    composition: &ITfRange,
    resolver: &dyn Resolver,
) -> Result<Vec<Run>> {
    let mut runs = Vec::new();
    // SAFETY: Windows lends the read cookie during OnEndEdit. Limit the
    // enumeration to this composition. All out slots live through each call.
    unsafe {
        let property = context.GetProperty(&GUID_PROP_ATTRIBUTE)?;
        let mut ranges = None;
        property.EnumRanges(cookie, &mut ranges, composition)?;
        if let Some(ranges) = ranges {
            loop {
                let mut next = [None];
                let mut fetched = 0;
                ranges.Next(&mut next, &mut fetched)?;
                let [Some(range)] = next else { break };
                let value = property.GetValue(cookie, &range)?;
                // Keep a registered range even if its provider is unavailable.
                // Two adjacent clauses with the same fallback style still have
                // a visible boundary. Unattributed gaps use the ordinary line.
                let Ok(atom) = i32::try_from(&value) else {
                    continue;
                };
                let clause_style = match resolver.resolve(atom as u32) {
                    Ok(Some(attr)) => style(attr),
                    Ok(None) | Err(_) => DEFAULT_STYLE,
                };
                let (mut begin, mut length) = (0, 0);
                range
                    .cast::<ITfRangeACP>()?
                    .GetExtent(&mut begin, &mut length)?;
                if length > 0
                    && let Some(end) = begin.checked_add(length)
                {
                    runs.push(Run {
                        range: begin..end,
                        style: clause_style,
                    });
                }
            }
        }
    }
    Ok(runs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tsf_unprojectable_runs_leave_a_default_marker() {
        for range in [0..1, 1..2] {
            let runs = [Run {
                range,
                style: ClauseStyle {
                    bold: true,
                    ..DEFAULT_STYLE
                },
            }];
            let clauses = project(&runs, 1..3, "🌲", None);
            assert_eq!(
                clauses,
                [Clause {
                    range: 0..4,
                    style: DEFAULT_STYLE
                }]
            );
        }
    }
}
