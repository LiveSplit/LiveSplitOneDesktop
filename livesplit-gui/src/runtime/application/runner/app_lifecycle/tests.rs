//! Pure permission tests; native reply scheduling is covered by the mailbox.

use crate::{
    WindowId, WindowKey,
    host::menu as menu_bar,
    platform::desktop::application::{Request, editing, window_target},
    runtime::application::{
        QuitDecision, QuitResponse, defer_quit,
        runner::app_lifecycle::{QuitFlow, close_target, deliver_in_order},
    },
    text::editor::editing::{Action, Focus},
};

#[test]
fn text_popup_is_edited_before_a_later_workflow_dismisses_it() {
    let source = WindowId::from_raw(1);
    let focus = Focus::default();

    let edit = editing::Request {
        source,
        target: source,
        field: focus.token(),
        action: Action::Undo,
    };

    let mut popup = (true, false);
    deliver_in_order(
        &mut popup,
        [
            Request::Edit(edit),
            Request::Menu(menu_bar::Command {
                generation: 0,
                index: 0,
            }),
        ],
        |(open, edited)| -> Result<(), ()> {
            assert!(*edited);
            *open = false;
            Ok(())
        },
        |(open, edited), request| {
            match request {
                Request::Edit(_) => {
                    assert!(*open);
                    *edited = true;
                }
                Request::Menu(_) => assert!(!*open),
                _ => panic!("the fixture only delivers an edit and a workflow"),
            }

            Ok(())
        },
    )
    .unwrap();
    assert_eq!(popup, (false, true));
}

#[test]
fn failed_popup_teardown_stops_native_workflow_delivery() {
    let mut delivered = false;

    let result = deliver_in_order(
        &mut delivered,
        [Request::Quit],
        |_| Err("fixture.teardown"),
        |delivered, _| {
            *delivered = true;
            Ok(())
        },
    );

    assert_eq!(result, Err("fixture.teardown"));
    assert!(!delivered);
}

#[test]
fn close_targets_its_original_window_or_popup_owner_before_dismissal() {
    let owner = WindowKey::new(1);
    let source = window_target::Source::new(WindowId::from_raw(2));
    let request = source.request();

    assert_eq!(
        close_target(&request, |_| Some(owner), |_| panic!("ordinary window")),
        Some(owner),
    );

    assert_eq!(
        close_target(&request, |_| None, |_| Some(owner)),
        Some(owner),
    );

    assert_eq!(close_target(&request, |_| None, |_| None), None);

    drop(source);
    let replacement = window_target::Source::new(request.window);

    assert_eq!(
        close_target(
            &request,
            |_| panic!("expired requests cannot observe a replacement"),
            |_| panic!("expired requests cannot observe a popup owner"),
        ),
        None,
    );

    assert_eq!(
        close_target(&replacement.request(), |_| Some(owner), |_| None),
        Some(owner),
    );
}

#[test]
fn failed_close_delivery_stops_the_rest_of_the_native_batch() {
    let source = window_target::Source::new(WindowId::from_raw(1));
    let mut delivered = Vec::new();

    let result = deliver_in_order(
        &mut delivered,
        [Request::Close(source.request()), Request::Reopen],
        |_| -> Result<(), &str> { panic!("close must resolve its popup before dismissal") },
        |delivered, request| {
            delivered.push(request);
            Err("fixture.close-teardown")
        },
    );

    assert_eq!(result, Err("fixture.close-teardown"));
    assert_eq!(delivered, [Request::Close(source.request())]);
}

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
