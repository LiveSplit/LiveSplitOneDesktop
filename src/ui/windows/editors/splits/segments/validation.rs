//! Field validation and time parsing shared by live feedback and commit. Callers supply the editor's current language.
use crate::ui::windows::editors::splits::segments::{SegmentCellChrome, SegmentCellKind};
use livesplit_core::{Lang, TimeSpan, run::editor::ParseError};
use livesplit_gui::widgets::TextInputHandle;

pub fn sync_segment_cell_invalid_state(
    handle: &TextInputHandle<SegmentCellChrome>,
    lang: Lang,
) -> bool {
    handle.with_field_mut(|field| {
        let current_text = field.input.text();
        let next_invalid = current_text != field.data.stored_value.borrow().as_str()
            && !segment_cell_text_is_valid(field.data.kind, current_text, lang);
        let changed = field.data.invalid != next_invalid;
        field.data.invalid = next_invalid;
        changed
    })
}

pub fn segment_cell_text_is_valid(kind: SegmentCellKind, text: &str, lang: Lang) -> bool {
    match kind {
        SegmentCellKind::Name | SegmentCellKind::GroupName => true,
        SegmentCellKind::SplitTime
        | SegmentCellKind::SegmentTime
        | SegmentCellKind::BestSegmentTime
        | SegmentCellKind::ComparisonTime(_) => parse_segment_time(text, lang).is_ok(),
    }
}

/// Segment times can be cleared or zero. Ignore surrounding whitespace from
/// a paste in both validation and commit. Only the timer offset may be negative.
pub fn parse_segment_time(text: &str, lang: Lang) -> Result<Option<TimeSpan>, ParseError> {
    let time = TimeSpan::parse_opt_with_lang(text.trim(), lang)
        .map_err(|source| ParseError::ParseTime { source })?;
    if time.is_some_and(|time| time < TimeSpan::zero()) {
        Err(ParseError::NegativeTimeNotAllowed)
    } else {
        Ok(time)
    }
}
