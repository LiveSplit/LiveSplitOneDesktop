//! Numeric metadata edits through the splits editor's ordinary input update.
//! The fixtures start with a saved run and a live language reader so a change
//! in presentation can be distinguished from a change to the run on disk.

use crate::{
    localization::LiveLanguage,
    ui::windows::splits_editor_window::{
        SplitsEditorWindow, controller::tests::window_with_run_and_appearance_reader,
    },
};
use livesplit_core::{Lang, Run, Segment, TimeSpan};
use livesplit_gui::{
    WindowPresentation,
    theme::{Appearance, LiveAppearance},
    widgets::{TextInputChrome, Update},
};

#[track_caller]
fn saved_editor(language: &LiveLanguage, offset: TimeSpan) -> SplitsEditorWindow {
    let mut run = Run::new();
    run.push_segment(Segment::new("Finish"));
    run.set_offset(offset);
    run.set_attempt_count(7);
    run.mark_as_unmodified();
    window_with_run_and_appearance_reader(
        run,
        language,
        LiveAppearance::new(Appearance::Dark).reader(),
    )
}

#[test]
fn equivalent_metadata_spellings_leave_saved_splits_clean() {
    let offset = TimeSpan::from_seconds(12.5);
    for edit_offset in [false, true] {
        let mut window = saved_editor(&LiveLanguage::new(Lang::English), offset);
        let (field, spelling) = if edit_offset {
            (window.metadata.offset.clone(), "0:12.500")
        } else {
            (window.metadata.attempts.clone(), "007")
        };
        field.with_field_mut(|field| field.input.set_text_and_reset_history(spelling.into()));
        window.apply_non_action_update(Update::none());
        assert!(!window.run().has_been_modified());
        assert!(!window.apply_non_action_update(Update::none()).needs_redraw);

        field.with_field_mut(|field| field.input.set_text_and_reset_history("invalid".into()));
        window.apply_non_action_update(Update::none());
        field.with_field_mut(|field| {
            assert!(field.data.invalid);
            assert!(field.data.on_blur(&mut field.input));
            assert_eq!(field.input.text(), spelling);
        });
        assert_eq!(window.run().offset(), offset);
        assert_eq!(window.run().attempt_count(), 7);
    }
}

#[test]
fn pasted_attempt_counts_accept_surrounding_whitespace_and_keep_the_draft() {
    let mut window = saved_editor(&LiveLanguage::new(Lang::English), TimeSpan::zero());
    let attempts = window.metadata.attempts.clone();

    for (text, invalid) in [(" 008 ", false), ("8 9", true)] {
        attempts.with_field_mut(|field| field.input.replace_text(text));
        window.apply_non_action_update(Update::none());
        assert_eq!(window.run().attempt_count(), 8);
        attempts.with_field_mut(|field| {
            assert_eq!(field.data.invalid, invalid);
            assert_eq!(field.input.text(), text);
        });
    }
}

#[test]
fn changing_the_editor_language_preserves_the_exact_saved_offset() {
    let mut language = LiveLanguage::new(Lang::English);
    let offset = TimeSpan::from_seconds(12.345678);
    let mut window = saved_editor(&language, offset);
    language.set(Lang::German);
    window.theme_changed();
    window.apply_non_action_update(Update::none());
    assert_eq!(window.run().offset(), offset);
    assert!(
        !window
            .metadata
            .offset
            .with_field_mut(|field| field.data.invalid)
    );
    assert!(!window.run().has_been_modified());

    window.metadata.offset.with_field_mut(|field| {
        field.input.set_text_and_reset_history(" 1,2345 ".into());
    });
    window.apply_non_action_update(Update::none());
    assert_eq!(
        window.run().offset(),
        TimeSpan::parse("1,2345", Lang::German).unwrap()
    );
    assert!(window.run().has_been_modified());
    assert!(!window.apply_non_action_update(Update::none()).needs_redraw);
}
