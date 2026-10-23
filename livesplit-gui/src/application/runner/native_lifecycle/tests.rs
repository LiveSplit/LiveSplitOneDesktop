//! Pure permission tests; native reply scheduling is covered by the mailbox.

use crate::application::{
    QuitDecision, QuitResponse, defer_quit, runner::native_lifecycle::QuitFlow,
};

#[test]
fn permission_is_delivered_once_and_prevents_recreation() {
    let mut flow = QuitFlow::default();
    assert_eq!(flow.take_decision(), None);
    assert!(!flow.terminating());
    flow.request(|| QuitResponse::Allowed);
    assert_eq!(flow.take_decision(), Some(QuitDecision::Allowed));
    assert!(flow.terminating());
    assert_eq!(flow.take_decision(), None);
    flow.request(|| panic!("authorized termination must not restart the workflow"));
}

#[test]
fn cancellation_allows_a_new_request() {
    let mut flow = QuitFlow::default();
    flow.request(|| QuitResponse::Cancelled);
    assert_eq!(flow.take_decision(), Some(QuitDecision::Cancelled));
    assert!(!flow.terminating());
    flow.request(|| QuitResponse::Allowed);
    assert_eq!(flow.take_decision(), Some(QuitDecision::Allowed));
}

#[test]
fn deferred_work_does_not_repeat_the_workflow_or_authorize_early() {
    for decision in [QuitDecision::Allowed, QuitDecision::Cancelled] {
        let (pending, completion) = defer_quit();
        let mut flow = QuitFlow::default();
        flow.request(|| QuitResponse::Deferred(pending));
        flow.request(|| panic!("pending termination must coalesce"));

        for _ in 0..3 {
            assert_eq!(flow.take_decision(), None);
            assert!(!flow.terminating());
        }

        completion.complete(decision);
        assert_eq!(flow.take_decision(), Some(decision));
        assert_eq!(flow.terminating(), decision == QuitDecision::Allowed);
        assert_eq!(flow.take_decision(), None);
    }
}

#[test]
fn abandoned_workflow_is_cancelled() {
    let (pending, completion) = defer_quit();
    let mut flow = QuitFlow::default();
    flow.request(|| QuitResponse::Deferred(pending));
    drop(completion);
    assert_eq!(flow.take_decision(), Some(QuitDecision::Cancelled));
    assert!(!flow.terminating());
}
