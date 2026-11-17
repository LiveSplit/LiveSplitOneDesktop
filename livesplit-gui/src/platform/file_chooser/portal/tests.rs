//! Portal request encoding and answer decoding, without a session bus.

use crate::{
    file_chooser::{FailureReason, FileChoice, FileChooser},
    platform::file_chooser::portal::*,
};
use std::{collections::HashMap, path::Path};
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};

#[test]
fn requests_are_published_under_the_senders_escaped_name() {
    assert_eq!(
        request_namespace(":1.42"),
        "/org/freedesktop/portal/desktop/request/1_42"
    );
}

/// The request a portal published under this connection, at `token`.
fn request(token: &str) -> OwnedObjectPath {
    ObjectPath::try_from(format!(
        "/org/freedesktop/portal/desktop/request/1_42/{token}"
    ))
    .unwrap()
    .into()
}

#[test]
fn only_the_answer_to_the_returned_request_ends_it() {
    // A portal that ignored the token published the request elsewhere, and
    // its cancellation may arrive before the call's reply.
    let handle = request("ignored_token");
    let cancelled = |request| Event::Response {
        request,
        code: 1,
        results: HashMap::new(),
    };

    assert!(decide(&cancelled(request("other")), &handle, ":1.7").is_none());
    assert_eq!(
        decide(&cancelled(handle.clone()), &handle, ":1.7")
            .unwrap()
            .unwrap(),
        FileChoice::Cancelled
    );
    assert_eq!(
        decide(
            &Event::Response {
                request: handle.clone(),
                code: 2,
                results: HashMap::new(),
            },
            &handle,
            ":1.7"
        )
        .unwrap()
        .unwrap_err()
        .reason,
        FailureReason::Interrupted
    );
}

#[test]
fn the_portal_that_took_the_request_exiting_ends_it() {
    let handle = request("livesplit_one_file_chooser");

    // The bus starting the portal for the call reports no previous owner.
    let started = Event::PortalOwnerChanged {
        previous: String::new(),
    };
    assert!(decide(&started, &handle, ":1.7").is_none());

    let exited = Event::PortalOwnerChanged {
        previous: ":1.7".to_owned(),
    };
    assert_eq!(
        decide(&exited, &handle, ":1.7")
            .unwrap()
            .unwrap_err()
            .reason,
        FailureReason::Interrupted
    );
}

#[test]
fn x11_parents_are_hexadecimal_window_ids() {
    assert_eq!(x11_parent(0x3a0_0007), "x11:3a00007");
}

#[test]
fn filters_become_globs_and_the_first_is_selected() {
    let chooser = FileChooser::open("Open")
        .filter("Splits", &["lss"])
        .filter("All Files", &["*"]);

    assert_eq!(
        filters(&chooser),
        [
            ("Splits".to_owned(), vec![(0, "*.lss".to_owned())]),
            ("All Files".to_owned(), vec![(0, "*".to_owned())]),
        ]
    );

    let options = options(&chooser);
    assert_eq!(
        options["current_filter"],
        Value::from(("Splits".to_owned(), vec![(0_u32, "*.lss".to_owned())]))
    );
    assert_eq!(options["modal"], Value::from(true));
}

#[test]
fn only_save_choosers_suggest_a_file_name() {
    let path = Path::new("/home/runner/splits.lss");
    let open = options(&FileChooser::open("Open").initial_path(Some(path)));
    let save = options(&FileChooser::save("Save", "Format:").initial_path(Some(path)));

    assert!(!open.contains_key("current_name"));
    assert_eq!(save["current_name"], Value::from("splits.lss"));

    for options in [open, save] {
        assert_eq!(
            options["current_folder"],
            Value::from(b"/home/runner\0".to_vec())
        );
        assert!(!options.contains_key("filters"));
    }
}

#[test]
fn the_first_returned_uri_is_the_selection() {
    let results = HashMap::from([(
        "uris".to_owned(),
        OwnedValue::try_from(Value::from(vec![
            "file:///home/runner/Speed%20Runs/a.lss".to_owned(),
            "file:///home/runner/b.lss".to_owned(),
        ]))
        .unwrap(),
    )]);

    assert_eq!(
        selected(&results).unwrap(),
        FileChoice::Selected("/home/runner/Speed Runs/a.lss".into())
    );
}

#[test]
fn an_empty_selection_is_a_cancellation_and_other_uris_fail() {
    let results = |uris: Vec<String>| {
        HashMap::from([(
            "uris".to_owned(),
            OwnedValue::try_from(Value::from(uris)).unwrap(),
        )])
    };

    assert_eq!(
        selected(&results(Vec::new())).unwrap(),
        FileChoice::Cancelled
    );
    assert_eq!(
        selected(&results(vec!["https://example.com/a.lss".to_owned()]))
            .unwrap_err()
            .reason,
        FailureReason::NotLocal
    );
    assert_eq!(
        selected(&HashMap::new()).unwrap_err().reason,
        FailureReason::Interrupted
    );
}
