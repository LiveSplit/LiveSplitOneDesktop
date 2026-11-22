//! Real cleaner replay, owned effects and cancellation without GUI resources.
//!
//! Fixtures identify removals by history entries, never by localized descriptions.
//! The caller applies tokens to its run just as the editor adapter does.

use crate::workflows::cleaning::*;
use livesplit_core::{Segment, Time, TimeSpan};

// A skipped split spanning two ten-second best segments yields two candidates
// when its recorded combined duration is five or six seconds.
const BEST_SEGMENT_SECONDS: f64 = 10.0;
const ATTEMPTS: [(i32, f64); 2] = [(1, 5.0), (2, 6.0)];

fn run_with_candidates() -> Run {
    let mut run = Run::new();

    for name in ["A", "B"] {
        let mut segment = Segment::new(name);
        segment.set_best_segment_time(
            Time::new().with_real_time(Some(TimeSpan::from_seconds(BEST_SEGMENT_SECONDS))),
        );
        run.push_segment(segment);
    }

    for (attempt, duration) in ATTEMPTS {
        run.segment_mut(0)
            .segment_history_mut()
            .insert(attempt, Time::new());

        run.segment_mut(1).segment_history_mut().insert(
            attempt,
            Time::new().with_real_time(Some(TimeSpan::from_seconds(duration))),
        );
    }

    run
}

fn replay(step: CleaningStep, lang: Lang) -> CleaningStep {
    let CleaningStep::Continue(replay) = step else {
        panic!("search resumes only from an owned replay cursor");
    };

    replay.next(lang)
}

fn prompt(step: CleaningStep, lang: Lang) -> CleaningPrompt {
    let CleaningStep::Prompt(prompt) = replay(step, lang) else {
        panic!("the fixture has another candidate");
    };
    prompt
}

fn apply(step: CleaningStep, run: &mut Run, lang: Lang) -> CleaningStep {
    let CleaningStep::Apply { clean_up, next } = step else {
        panic!("accepting a candidate emits an owned cleanup token");
    };

    SumOfBestCleaner::new(run, lang).apply(clean_up);
    CleaningStep::Continue(next)
}

#[test]
fn replay_retains_skipped_entries_after_applying_later_cleanup() {
    let mut run = run_with_candidates();
    let first = prompt(CleaningStep::start(&run), Lang::English);

    let second = prompt(
        first.respond(SumOfBestCleaningDecision::Skip),
        Lang::English,
    );

    let next = apply(
        second.respond(SumOfBestCleaningDecision::Apply),
        &mut run,
        Lang::English,
    );

    assert!(matches!(
        replay(next, Lang::English),
        CleaningStep::Finished
    ));
    assert!(run.segment(1).segment_history().get(1).is_some());
    assert!(run.segment(1).segment_history().get(2).is_none());
}

#[test]
fn replay_applies_prior_removals_before_selecting_the_next_owned_token() {
    let mut run = run_with_candidates();
    let first = prompt(CleaningStep::start(&run), Lang::German);
    let next = first.respond(SumOfBestCleaningDecision::Apply);
    // Selecting an effect does not mutate caller-owned run data.
    assert!(run.segment(1).segment_history().get(1).is_some());
    let next = apply(next, &mut run, Lang::German);
    assert!(run.segment(1).segment_history().get(1).is_none());
    let second = prompt(next, Lang::German);

    let next = apply(
        second.respond(SumOfBestCleaningDecision::Apply),
        &mut run,
        Lang::German,
    );

    assert!(run.segment(1).segment_history().get(2).is_none());
    assert!(matches!(replay(next, Lang::German), CleaningStep::Finished));
}

#[test]
fn cancelling_keeps_earlier_accepted_edits_and_never_applies_the_current_candidate() {
    for accept_first in [false, true] {
        let mut run = run_with_candidates();
        let mut current = prompt(CleaningStep::start(&run), Lang::Japanese);

        if accept_first {
            let next = apply(
                current.respond(SumOfBestCleaningDecision::Apply),
                &mut run,
                Lang::Japanese,
            );

            current = prompt(next, Lang::Japanese);
        }

        assert!(matches!(
            current.respond(SumOfBestCleaningDecision::Cancel),
            CleaningStep::Finished
        ));

        assert_eq!(
            run.segment(1).segment_history().get(1).is_none(),
            accept_first
        );

        assert!(run.segment(1).segment_history().get(2).is_some());
    }
}

#[test]
fn only_an_empty_initial_search_reports_nothing_to_clean() {
    let mut empty = Run::new();
    empty.push_segment(Segment::new("fixture.segment"));
    assert!(matches!(
        replay(CleaningStep::start(&empty), Lang::German),
        CleaningStep::Empty
    ));
    let run = run_with_candidates();
    let first = prompt(CleaningStep::start(&run), Lang::German);
    let second = prompt(first.respond(SumOfBestCleaningDecision::Skip), Lang::German);
    assert!(matches!(
        replay(
            second.respond(SumOfBestCleaningDecision::Skip),
            Lang::German
        ),
        CleaningStep::Finished
    ));

    for (attempt, _) in ATTEMPTS {
        assert!(run.segment(1).segment_history().get(attempt).is_some());
    }
}

#[test]
fn repeating_a_question_uses_current_language_without_advancing_or_comparing_text() {
    let mut run = run_with_candidates();
    let first = prompt(CleaningStep::start(&run), Lang::German);
    let repeated = prompt(first.repeat(), Lang::Japanese);
    let mut oracle_run = run.clone();
    let mut oracle = SumOfBestCleaner::new(&mut oracle_run, Lang::Japanese);
    let expected = oracle
        .next_potential_clean_up()
        .expect("the independent core traversal finds its first candidate")
        .to_string();
    assert_eq!(repeated.description(), expected);

    apply(
        repeated.respond(SumOfBestCleaningDecision::Apply),
        &mut run,
        Lang::Japanese,
    );

    assert!(run.segment(1).segment_history().get(1).is_none());
    assert!(run.segment(1).segment_history().get(2).is_some());
}
