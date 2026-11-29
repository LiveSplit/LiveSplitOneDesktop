//! Portal request encoding and answer decoding, without a session bus.

use crate::{
    host::file_chooser::{FailureReason, FileChoice, FileChooser},
    platform::desktop::portal::*,
};
use std::{collections::HashMap, path::Path};
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};

#[test]
fn response_subscription_includes_legacy_numeric_paths() {
    let handle = ObjectPath::try_from(format!("{REQUEST_NAMESPACE}/1234")).unwrap();
    let rule = MatchRule::builder()
        .path_namespace(REQUEST_NAMESPACE)
        .unwrap()
        .build();
    let message = Message::signal(handle.clone(), REQUEST, RESPONSE)
        .unwrap()
        .build(&(1_u32, HashMap::<String, OwnedValue>::new()))
        .unwrap();
    assert!(rule.matches(&message).unwrap());
    assert_eq!(
        decide(&Event::read(&message).unwrap(), &handle, ":1.7", answer)
            .unwrap()
            .unwrap(),
        FileChoice::Cancelled
    );
}

#[test]
fn a_malformed_successful_reply_is_an_interrupted_interaction() {
    let call = Message::method_call(PATH, "OpenFile")
        .unwrap()
        .build(&())
        .unwrap();
    let reply = Message::method_return(&call.header())
        .unwrap()
        .sender(":1.7")
        .unwrap()
        .build(&42_u32)
        .unwrap();
    assert_eq!(
        reply_identity(&reply).unwrap_err().reason,
        FailureReason::Interrupted
    );
}

/// The request a portal published under this connection, at `token`.
#[track_caller]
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

    assert!(decide(&cancelled(request("other")), &handle, ":1.7", answer).is_none());
    assert_eq!(
        decide(&cancelled(handle.clone()), &handle, ":1.7", answer)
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
            ":1.7",
            answer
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
    assert!(decide(&started, &handle, ":1.7", answer).is_none());

    let exited = Event::PortalOwnerChanged {
        previous: ":1.7".to_owned(),
    };
    assert_eq!(
        decide(&exited, &handle, ":1.7", answer)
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
fn only_an_extensionless_save_with_a_concrete_selected_filter_gets_a_suffix() {
    let chooser = FileChooser::save("Save", "Format")
        .filter("Splits", &["lss"])
        .filter("All", &["*"]);
    let offered = filters(&chooser);
    for (typed, filter, expected) in [
        ("practice", 0, FileChoice::CreateNew("practice.lss".into())),
        ("practice", 1, FileChoice::Selected("practice".into())),
        (
            "practice.LSS",
            0,
            FileChoice::Selected("practice.LSS".into()),
        ),
        (
            "practice.custom",
            0,
            FileChoice::Selected("practice.custom".into()),
        ),
    ] {
        let results = HashMap::from([(
            "current_filter".into(),
            OwnedValue::try_from(Value::from(offered[filter].clone())).unwrap(),
        )]);
        let choice = FileChoice::Selected(typed.into());
        assert_eq!(
            save::complete_name(&chooser, choice, &results).unwrap(),
            expected
        );
    }
    let bare = || FileChoice::Selected("practice".into());
    assert_eq!(
        save::complete_name(&chooser, bare(), &HashMap::new()).unwrap(),
        bare()
    );
    let one = FileChooser::save("Save", "Format").filter("Splits", &["lss"]);
    assert_eq!(
        save::complete_name(&one, bare(), &HashMap::new()).unwrap(),
        FileChoice::CreateNew("practice.lss".into())
    );
    let open = FileChooser::open("Open").filter("Splits", &["lss"]);
    assert_eq!(
        save::complete_name(&open, bare(), &HashMap::new()).unwrap(),
        bare()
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

#[test]
fn screen_color_preserves_srgb_and_distinguishes_cancel_from_invalid_data() {
    use crate::graphics::color::editing::ColorValue;
    #[track_caller]
    fn results(rgb: (f64, f64, f64)) -> HashMap<String, OwnedValue> {
        HashMap::from([(
            "color".to_owned(),
            OwnedValue::try_from(Value::from(rgb)).unwrap(),
        )])
    }

    assert_eq!(
        color_answer(RESPONSE_SUCCESS, &results((0.25, 0.5, 1.0))).unwrap(),
        Some(ColorValue::new(0.25, 0.5, 1.0, 1.0))
    );
    assert_eq!(
        color_answer(RESPONSE_CANCELLED, &HashMap::new()).unwrap(),
        None
    );
    assert!(color_answer(RESPONSE_SUCCESS, &HashMap::new()).is_err());
    assert!(color_answer(RESPONSE_SUCCESS, &results((f64::NAN, 0., 0.))).is_err());
}
