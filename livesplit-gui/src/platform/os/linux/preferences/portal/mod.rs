//! Read-only Settings portal transport, independent of windows and theme policy.
//!
//! Native signals invalidate snapshots rather than injecting their payloads: a
//! queued notification from an old provider cannot overwrite a newer provider's
//! values. Subscribe before the initial read and retain the namespace and owner matches
//! until the private connection closes. All I/O runs on the supplied executor.

mod values;

use crate::{
    diagnostics,
    platform::os::linux::preferences::{
        cache::Cache,
        portal::values::{GNOME, KDE, NAMESPACE, Settings},
    },
};
use futures_lite::{StreamExt, future};
use std::time::Duration;
use tokio::sync::mpsc;
use zbus::{
    MatchRule, Message, MessageStream, Proxy, connection, fdo::DBusProxy, message::Type,
    proxy::MethodFlags,
};

const SERVICE: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
const INTERFACE: &str = "org.freedesktop.portal.Settings";
const SETTING_CHANGED: &str = "SettingChanged";
const OWNER_CHANGED: &str = "NameOwnerChanged";
const BUS_SERVICE: &str = "org.freedesktop.DBus";
// zvariant gives fixed Rust arrays a structure signature. Keep this explicitly
// a slice so ReadAll receives the protocol's string array (`as`), not `(s)`.
const NAMESPACES: &[&str] = &[NAMESPACE, GNOME, KDE];
// Bound a slow/unresponsive optional service without blocking the UI. This timer
// exists only while an actual method call is outstanding, never while idle.
const METHOD_TIMEOUT: Duration = Duration::from_secs(5);

enum Input {
    Message(Option<zbus::Result<Message>>),
    Refresh(Option<()>),
}

pub(crate) async fn watch(cache: &Cache, mut refresh: mpsc::Receiver<()>) -> zbus::Result<()> {
    // Construction happens inside BackgroundExecutor's Tokio task. zbus uses that
    // runtime even if another dependency also enables its async-io feature; no
    // dedicated bus executor thread or preferences polling thread is necessary.
    let connection = connection::Builder::session()?
        .internal_executor(false)
        .method_timeout(METHOD_TIMEOUT)
        .build()
        .await?;
    let mut messages = MessageStream::from(&connection);
    let bus = DBusProxy::new(&connection).await?;
    for &namespace in NAMESPACES {
        let settings = MatchRule::builder()
            .msg_type(Type::Signal)
            .sender(SERVICE)?
            .path(PATH)?
            .interface(INTERFACE)?
            .member(SETTING_CHANGED)?
            .arg(0, namespace)?
            .build();
        bus.add_match_rule(settings).await?;
    }
    let owners = MatchRule::builder()
        .msg_type(Type::Signal)
        .sender(BUS_SERVICE)?
        .interface(BUS_SERVICE)?
        .member(OWNER_CHANGED)?
        .arg(0, SERVICE)?
        .build();
    // One stream preserves ordering across settings and provider changes.
    // Closing this private connection also removes all its match rules.
    bus.add_match_rule(owners).await?;
    let proxy = Proxy::new(&connection, SERVICE, PATH, INTERFACE).await?;
    read(&proxy, cache, true).await;

    loop {
        let input = future::race(async { Input::Message(messages.next().await) }, async {
            Input::Refresh(refresh.recv().await)
        })
        .await;

        match input {
            Input::Message(Some(Ok(message))) => {
                if invalidates(&message) {
                    read(&proxy, cache, false).await;
                }
            }
            Input::Message(Some(Err(error))) => return Err(error),
            Input::Message(None) => {
                return Err(zbus::Error::Failure(
                    "Linux preference connection closed".into(),
                ));
            }
            Input::Refresh(Some(())) => read(&proxy, cache, false).await,
            Input::Refresh(None) => return Ok(()),
        }
    }
}

async fn read(proxy: &Proxy<'_>, cache: &Cache, allow_start: bool) {
    // ReadAll exists in older portals too and handles missing optional keys
    // without failing the whole snapshot. After startup, stale owner-change
    // notifications must not repeatedly auto-start a stopped desktop service.
    let flags = if allow_start {
        None
    } else {
        Some(MethodFlags::NoAutoStart)
    };
    let result: zbus::Result<Option<Settings>> = proxy
        .call_with_flags("ReadAll", flags.into_iter().collect(), &(NAMESPACES,))
        .await;

    match result {
        Ok(Some(settings)) => return cache.publish(values::decode(&settings)),
        Ok(None) => diagnostics::report(format_args!("Linux preference ReadAll returned no reply")),
        Err(error) => diagnostics::report(format_args!(
            "Cannot read Linux appearance preferences: {error}"
        )),
    }

    // An unreachable portal withdraws the desktop scheme so Automatic can
    // use its fallback. Accessibility preferences keep their last successful reads.
    cache.clear_color_scheme();
}

fn invalidates(message: &Message) -> bool {
    let header = message.header();

    if header.message_type() != Type::Signal {
        return false;
    }

    if header
        .interface()
        .is_some_and(|interface| interface.as_str() == INTERFACE)
        && header
            .member()
            .is_some_and(|member| member.as_str() == SETTING_CHANGED)
        && header.path().is_some_and(|path| path.as_str() == PATH)
    {
        let body = message.body();

        return match body.deserialize::<(&str, &str, zbus::zvariant::Value<'_>)>() {
            Ok((namespace, key, _)) => values::is_supported(namespace, key),
            Err(error) => {
                diagnostics::report(format_args!("Invalid Linux preference signal: {error}"));
                false
            }
        };
    }

    if header
        .sender()
        .is_some_and(|sender| sender.as_str() == BUS_SERVICE)
        && header
            .interface()
            .is_some_and(|interface| interface.as_str() == BUS_SERVICE)
        && header
            .member()
            .is_some_and(|member| member.as_str() == OWNER_CHANGED)
    {
        let body = message.body();

        return match body.deserialize::<(&str, &str, &str)>() {
            // Losing the provider withdraws its scheme too. Read the current
            // owner without auto-start so a queued loss cannot erase a
            // replacement provider's newer snapshot.
            Ok((service, _, _)) => service == SERVICE,
            Err(error) => {
                diagnostics::report(format_args!(
                    "Invalid Linux preference owner signal: {error}"
                ));
                false
            }
        };
    }

    false
}

#[cfg(test)]
mod tests;
