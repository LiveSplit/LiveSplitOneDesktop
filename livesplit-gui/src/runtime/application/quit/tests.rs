//! Quit completion and cancellation lifetimes without an event loop or native UI.
//! Observers never own continuations; no scheduling or platform calls are involved.

use crate::runtime::application::quit::*;

#[test]
fn alternative_continuations_keep_one_pending_decision_until_the_last_drop() {
    let (pending, completion) = defer_quit();
    let observer = pending.clone();
    let alternative = completion.clone();
    drop(completion);
    assert_eq!(pending.decision(), None);
    drop(alternative);
    assert_eq!(pending.decision(), Some(QuitDecision::Cancelled));
    assert_eq!(observer.decision(), Some(QuitDecision::Cancelled));
}

#[test]
fn permission_and_cancellation_are_terminal_even_while_other_buttons_remain() {
    for decision in [QuitDecision::Allowed, QuitDecision::Cancelled] {
        let (pending, completion) = defer_quit();
        let alternative = completion.clone();
        let retained_configuration = completion.clone();
        completion.complete(decision);
        assert_eq!(pending.decision(), Some(decision));
        alternative.complete(if decision == QuitDecision::Allowed {
            QuitDecision::Cancelled
        } else {
            QuitDecision::Allowed
        });
        drop(retained_configuration);
        assert_eq!(pending.clone().decision(), Some(decision));
    }
}
