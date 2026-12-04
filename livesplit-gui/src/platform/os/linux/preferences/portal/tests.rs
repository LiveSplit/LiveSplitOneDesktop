//! Hermetic signal filtering and an opt-in private-bus transport/lifetime test.
//!
//! The integration fixture must run under dbus-run-session, never on the user's
//! session bus. It supplies a fake Settings provider, emits notifications and
//! tests cancellation without a desktop, GPU, process-global state or OS changes.

use crate::platform::os::linux::preferences::portal::*;
use zbus::zvariant::Value;

#[test]
fn read_all_arguments_have_the_portals_string_array_signature() {
    let message = Message::method_call(PATH, "ReadAll")
        .unwrap()
        .build(&(NAMESPACES,))
        .unwrap();
    assert_eq!(message.body().signature().to_string(), "as");
}

#[track_caller]
fn setting(namespace: &str, key: &str) -> Message {
    Message::signal(PATH, INTERFACE, SETTING_CHANGED)
        .unwrap()
        .sender(":1.42")
        .unwrap()
        .build(&(namespace, key, Value::from(1_u32)))
        .unwrap()
}

#[test]
fn only_supported_keys_and_new_service_owners_invalidate_the_snapshot() {
    assert!(invalidates(&setting(NAMESPACE, "contrast")));
    assert!(invalidates(&setting(NAMESPACE, "reduced-motion")));
    assert!(invalidates(&setting(GNOME, "text-scaling-factor")));
    assert!(invalidates(&setting(KDE, "font")));
    assert!(!invalidates(&setting(KDE, "text-scaling-factor")));
    assert!(!invalidates(&setting(NAMESPACE, "color-scheme")));
    assert!(!invalidates(&setting("org.example.private", "contrast")));
    let malformed = Message::signal(PATH, INTERFACE, SETTING_CHANGED)
        .unwrap()
        .build(&(NAMESPACE, "contrast"))
        .unwrap();
    assert!(!invalidates(&malformed));

    for (new_owner, expected) in [("", false), (":1.24", true)] {
        let message = Message::signal("/org/freedesktop/DBus", BUS_SERVICE, OWNER_CHANGED)
            .unwrap()
            .sender(BUS_SERVICE)
            .unwrap()
            .build(&(SERVICE, ":1.12", new_owner))
            .unwrap();
        assert_eq!(invalidates(&message), expected);
    }
}

#[test]
#[ignore = "requires an isolated dbus-run-session with LSO_PRIVATE_DBUS_TEST=1; never use the desktop bus"]
fn private_bus_preferences_follow_changes_provider_replacement_and_drop() {
    use crate::{
        BackgroundExecutor,
        appearance::theme::{Contrast, Motion, TextScale},
        host::wake::WakeHandle,
        platform::{desktop::preferences::Visual, os::linux::preferences::Changes},
    };

    use std::{collections::HashMap, env, sync::Mutex};
    use zbus::{Connection, zvariant::OwnedValue};

    const TEST_TIMEOUT: Duration = Duration::from_secs(5);
    const CLOSED_OBSERVATION: Duration = Duration::from_millis(100);

    assert_eq!(
        env::var("LSO_PRIVATE_DBUS_TEST").as_deref(),
        Ok("1"),
        "run this case only inside its private dbus-run-session"
    );

    struct Provider(Arc<Mutex<(u32, u32, f64)>>);

    #[zbus::interface(name = "org.freedesktop.portal.Settings")]
    impl Provider {
        #[zbus(name = "ReadAll")]
        #[track_caller]
        fn read_all(&self, _namespaces: Vec<String>) -> Settings {
            let (motion, contrast, scale) =
                *self.0.lock().expect("fixture settings are not poisoned");
            HashMap::from([
                (
                    GNOME.into(),
                    HashMap::from([("text-scaling-factor".into(), OwnedValue::from(scale))]),
                ),
                (
                    NAMESPACE.into(),
                    HashMap::from([
                        ("reduced-motion".into(), OwnedValue::from(motion)),
                        ("contrast".into(), OwnedValue::from(contrast)),
                    ]),
                ),
            ])
        }
    }

    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let control = Connection::session().await.unwrap();
        let bus = DBusProxy::new(&control).await.unwrap();

        assert!(
            !bus.name_has_owner(SERVICE.try_into().unwrap())
                .await
                .unwrap(),
            "a private bus has no real desktop portal"
        );

        let initial = Arc::new(Mutex::new((1, 1, 1.25)));
        let provider = connection::Builder::session()
            .unwrap()
            .name(SERVICE)
            .unwrap()
            .serve_at(PATH, Provider(initial.clone()))
            .unwrap()
            .build()
            .await
            .unwrap();
        let (sent, mut received) = mpsc::unbounded_channel();
        let wake = WakeHandle::from_callback(move || {
            // The receiver is intentionally gone after fixture teardown.
            let _ = sent.send(());
        });
        let mut changes = Changes::new(wake.clone());
        changes.start(BackgroundExecutor::new(runtime.handle().clone(), wake));
        tokio::time::timeout(TEST_TIMEOUT, received.recv())
            .await
            .unwrap()
            .unwrap();

        assert_eq!(
            changes.visual(),
            Visual {
                motion: Some(Motion::Reduced),
                contrast: Some(Contrast::Increased),
                text_scale: TextScale::new(1.25)
            }
        );

        assert!(changes.take_changed());

        *initial.lock().unwrap() = (0, 0, 1.0);
        // A stale payload must only invalidate; the fresh ReadAll is authoritative.
        provider
            .emit_signal(
                None::<&str>,
                PATH,
                INTERFACE,
                SETTING_CHANGED,
                &(GNOME, "text-scaling-factor", Value::from(2.25_f64)),
            )
            .await
            .unwrap();
        tokio::time::timeout(TEST_TIMEOUT, received.recv())
            .await
            .unwrap()
            .unwrap();

        assert_eq!(
            changes.visual(),
            Visual {
                motion: Some(Motion::Full),
                contrast: Some(Contrast::Standard),
                text_scale: Some(TextScale::DEFAULT)
            }
        );

        assert!(changes.take_changed());

        provider.release_name(SERVICE).await.unwrap();
        let replacement = connection::Builder::session()
            .unwrap()
            .name(SERVICE)
            .unwrap()
            .serve_at(PATH, Provider(Arc::new(Mutex::new((1, 1, 1.25)))))
            .unwrap()
            .build()
            .await
            .unwrap();
        tokio::time::timeout(TEST_TIMEOUT, received.recv())
            .await
            .unwrap()
            .unwrap();

        assert_eq!(
            changes.visual(),
            Visual {
                motion: Some(Motion::Reduced),
                contrast: Some(Contrast::Increased),
                text_scale: TextScale::new(1.25)
            }
        );

        assert!(changes.take_changed());
        let cache = changes.cache.clone();
        drop(changes);

        while received.try_recv().is_ok() {}

        replacement
            .emit_signal(
                None::<&str>,
                PATH,
                INTERFACE,
                SETTING_CHANGED,
                &(NAMESPACE, "contrast", Value::from(0_u32)),
            )
            .await
            .unwrap();

        assert!(
            tokio::time::timeout(CLOSED_OBSERVATION, received.recv())
                .await
                .is_err()
        );

        assert_eq!(cache.visual(), Visual::default());
        assert!(!cache.take_changed());
    });
}
