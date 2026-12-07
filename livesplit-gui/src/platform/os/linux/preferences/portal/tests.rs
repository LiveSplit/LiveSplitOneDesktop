//! Hermetic signal filtering and an opt-in private-bus transport/lifetime test.
//!
//! The integration fixture must run under dbus-run-session, never on the user's
//! session bus. It supplies a fake Settings provider, emits notifications and
//! tests cancellation without a desktop, GPU, process-global state or OS changes.

use crate::{
    BackgroundExecutor, WindowTheme,
    appearance::theme::{Contrast, Motion, TextScale},
    host::wake::WakeHandle,
    platform::{
        desktop::preferences::{ColorScheme, Visual},
        os::linux::preferences::{Changes, portal::*},
    },
};
use std::{
    collections::HashMap,
    env,
    sync::{Arc, Mutex},
};
use tokio::{
    runtime::{Builder, Handle},
    time::error::Elapsed,
};
use zbus::{
    Connection,
    zvariant::{OwnedValue, Value},
};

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
fn only_supported_keys_and_service_owner_changes_invalidate_the_snapshot() {
    assert!(invalidates(&setting(NAMESPACE, "contrast")));
    assert!(invalidates(&setting(NAMESPACE, "reduced-motion")));
    assert!(invalidates(&setting(NAMESPACE, "color-scheme")));
    assert!(invalidates(&setting(GNOME, "text-scaling-factor")));
    assert!(invalidates(&setting(KDE, "font")));
    assert!(!invalidates(&setting(KDE, "text-scaling-factor")));
    assert!(!invalidates(&setting(NAMESPACE, "accent-color")));
    assert!(!invalidates(&setting("org.example.private", "contrast")));
    let malformed = Message::signal(PATH, INTERFACE, SETTING_CHANGED)
        .unwrap()
        .build(&(NAMESPACE, "contrast"))
        .unwrap();
    assert!(!invalidates(&malformed));

    for new_owner in ["", ":1.24"] {
        let message = Message::signal("/org/freedesktop/DBus", BUS_SERVICE, OWNER_CHANGED)
            .unwrap()
            .sender(BUS_SERVICE)
            .unwrap()
            .build(&(SERVICE, ":1.12", new_owner))
            .unwrap();
        assert!(invalidates(&message));
    }
}

// A timeout bounds a missing notification without sleeping between changes.
const TEST_TIMEOUT: Duration = Duration::from_secs(5);
const CLOSED_OBSERVATION: Duration = Duration::from_millis(100);

#[derive(Clone, Copy)]
struct SettingsValues {
    motion: u32,
    contrast: u32,
    text_scale: f64,
    scheme: Option<u32>,
}

#[derive(Clone)]
struct Provider(Arc<Mutex<SettingsValues>>);

impl Provider {
    fn new(values: SettingsValues) -> Self {
        Self(Arc::new(Mutex::new(values)))
    }

    async fn serve(&self) -> zbus::Result<Connection> {
        connection::Builder::session()?
            .name(SERVICE)?
            .serve_at(PATH, self.clone())?
            .build()
            .await
    }
}

#[zbus::interface(name = "org.freedesktop.portal.Settings")]
impl Provider {
    #[zbus(name = "ReadAll")]
    #[track_caller]
    fn read_all(&self, _namespaces: Vec<String>) -> Settings {
        let values = *self.0.lock().expect("fixture settings are not poisoned");
        let mut keys = HashMap::from([
            ("reduced-motion".into(), OwnedValue::from(values.motion)),
            ("contrast".into(), OwnedValue::from(values.contrast)),
        ]);

        if let Some(scheme) = values.scheme {
            keys.insert("color-scheme".into(), OwnedValue::from(scheme));
        }

        HashMap::from([
            (NAMESPACE.into(), keys),
            (
                GNOME.into(),
                HashMap::from([(
                    "text-scaling-factor".into(),
                    OwnedValue::from(values.text_scale),
                )]),
            ),
        ])
    }
}

async fn notify(
    provider: &Connection,
    namespace: &str,
    key: &str,
    stale_value: Value<'_>,
) -> zbus::Result<()> {
    // Deliberately stale payload. Only the provider's current ReadAll response
    // is authoritative, even when the signal arrived from its predecessor.
    provider
        .emit_signal(
            None::<&str>,
            PATH,
            INTERFACE,
            SETTING_CHANGED,
            &(namespace, key, stale_value),
        )
        .await
}

struct Watcher {
    changes: Changes,
    wakes: mpsc::UnboundedReceiver<()>,
}

impl Watcher {
    fn start(handle: &Handle) -> Self {
        let (sent, wakes) = mpsc::unbounded_channel();
        let wake = WakeHandle::from_callback(move || {
            // The receiver is intentionally gone after teardown.
            let _ = sent.send(());
        });
        let mut changes = Changes::new(wake.clone());
        changes.start(BackgroundExecutor::new(handle.clone(), wake));
        Self { changes, wakes }
    }

    async fn next(&mut self) -> Result<Option<Visual>, Elapsed> {
        let wake = tokio::time::timeout(TEST_TIMEOUT, self.wakes.recv()).await?;
        Ok((wake.is_some() && self.changes.take_changed()).then(|| self.changes.visual()))
    }
}

#[test]
#[ignore = "requires an isolated dbus-run-session with LSO_PRIVATE_DBUS_TEST=1; never use the desktop bus"]
fn private_bus_preferences_follow_changes_provider_replacement_and_drop() {
    assert_eq!(
        env::var("LSO_PRIVATE_DBUS_TEST").as_deref(),
        Ok("1"),
        "run this case only inside its private dbus-run-session"
    );
    let runtime = Builder::new_current_thread().enable_all().build().unwrap();
    runtime.block_on(async {
        let control = Connection::session().await.unwrap();
        let bus = DBusProxy::new(&control).await.unwrap();
        assert!(
            !bus.name_has_owner(SERVICE.try_into().unwrap())
                .await
                .unwrap(),
            "a private bus has no real desktop portal"
        );

        let initial = SettingsValues {
            motion: 1,
            contrast: 1,
            text_scale: 1.25,
            // GNOME's Default reports zero at startup.
            scheme: Some(0),
        };
        let light = Visual {
            motion: Some(Motion::Reduced),
            contrast: Some(Contrast::Increased),
            text_scale: TextScale::new(1.25),
            color_scheme: Some(ColorScheme(Some(WindowTheme::Light))),
        };
        let settings = Provider::new(initial);
        let provider = settings.serve().await.unwrap();
        let mut watcher = Watcher::start(runtime.handle());
        assert_eq!(watcher.next().await.unwrap(), Some(light));

        // Leave the accessibility values steady so only a scheme change can
        // wake the UI. A missing key after Light must withdraw that preference.
        for (scheme, expected) in [
            (Some(1), Some(WindowTheme::Dark)),
            (Some(2), Some(WindowTheme::Light)),
            (Some(1), Some(WindowTheme::Dark)),
            (Some(0), Some(WindowTheme::Light)),
            (None, None),
        ] {
            settings.0.lock().unwrap().scheme = scheme;
            notify(&provider, NAMESPACE, "color-scheme", Value::from(0_u32))
                .await
                .unwrap();
            assert_eq!(
                watcher.next().await.unwrap(),
                Some(Visual {
                    color_scheme: Some(ColorScheme(expected)),
                    ..light
                })
            );
        }

        *settings.0.lock().unwrap() = SettingsValues {
            motion: 0,
            contrast: 0,
            text_scale: 1.5,
            scheme: Some(2),
        };
        notify(
            &provider,
            GNOME,
            "text-scaling-factor",
            Value::from(2.25_f64),
        )
        .await
        .unwrap();
        let updated = Visual {
            motion: Some(Motion::Full),
            contrast: Some(Contrast::Standard),
            text_scale: TextScale::new(1.5),
            ..light
        };
        assert_eq!(watcher.next().await.unwrap(), Some(updated));

        provider.release_name(SERVICE).await.unwrap();
        assert_eq!(
            watcher.next().await.unwrap(),
            Some(Visual {
                color_scheme: Some(ColorScheme(None)),
                ..updated
            })
        );
        let replacement = Provider::new(initial).serve().await.unwrap();
        assert_eq!(watcher.next().await.unwrap(), Some(light));

        let Watcher { changes, mut wakes } = watcher;
        let cache = changes.cache.clone();
        drop(changes);
        while wakes.try_recv().is_ok() {}

        notify(&replacement, NAMESPACE, "contrast", Value::from(0_u32))
            .await
            .unwrap();
        assert!(
            tokio::time::timeout(CLOSED_OBSERVATION, wakes.recv())
                .await
                .is_err()
        );
        assert_eq!(cache.visual(), Visual::default());
        assert!(!cache.take_changed());
    });
}
