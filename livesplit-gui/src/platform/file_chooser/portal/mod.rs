//! File choosers through the xdg desktop portal's FileChooser interface.
//!
//! The request is a D-Bus conversation on the background executor, so the UI
//! thread keeps running its event loop and answering the compositor while the
//! chooser is open. Blocking on the portal from the UI thread, as rfd's
//! synchronous API does on Linux, gets every window reported as not
//! responding. rfd's asynchronous API instead moves raw window handles to
//! another thread and creates its own Wayland connection there, so this
//! backend talks to the portal itself, as the Settings portal client does.
//!
//! Each chooser gets a private bus connection. That keeps the request token
//! unique without process-wide state, since the request's object path also
//! contains the connection's unique name, and it closes a chooser whose answer
//! is no longer wanted: the portal closes a sender's requests when the sender
//! disconnects, which happens when the background task is dropped.
//!
//! Desktops without a portal get a reported failure rather than a toolkit
//! fallback. Every supported desktop ships one, and a fallback would need a
//! toolkit dependency or a helper process.

use crate::{
    BackgroundExecutor, BackgroundTask,
    file_chooser::{FileChoice, FileChooser, Mode},
    platform::backend::NativeWindow,
};
use futures_lite::StreamExt;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    collections::HashMap, ffi::OsStr, os::unix::ffi::OsStrExt, path::PathBuf, time::Duration,
};
use zbus::{
    Connection, MatchRule, MessageStream, Proxy, connection,
    message::Type,
    zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value},
};

#[cfg(test)]
mod tests;

const SERVICE: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
const FILE_CHOOSER: &str = "org.freedesktop.portal.FileChooser";
const REQUEST: &str = "org.freedesktop.portal.Request";
const RESPONSE: &str = "Response";
/// The request path's last element. It only has to be unique per connection,
/// and every chooser uses a connection of its own.
const TOKEN: &str = "livesplit_one_file_chooser";
/// Bounds the method calls that start a chooser, never the user's
/// interaction with it, which only ends with the Response signal.
const METHOD_TIMEOUT: Duration = Duration::from_secs(5);
/// `Response` codes the portal documents: the user selected something or
/// cancelled. Anything else means the interaction ended some other way.
const RESPONSE_SUCCESS: u32 = 0;
const RESPONSE_CANCELLED: u32 = 1;
/// The kinds of patterns in a portal filter.
const GLOB_PATTERN: u32 = 0;

/// Show `chooser` for `owner` without blocking the UI thread.
pub(crate) fn show(
    chooser: FileChooser,
    owner: Option<&NativeWindow>,
    executor: &BackgroundExecutor,
) -> BackgroundTask<FileChoice> {
    // The handle is only valid on the UI thread, so the identifier is
    // formatted here and only the string reaches the background task.
    let parent = owner.map_or_else(String::new, parent_window);

    executor.spawn(async move {
        choose(&chooser, &parent)
            .await
            .unwrap_or_else(|error| FileChoice::Failed(error.to_string()))
    })
}

/// The portal's identifier for the window a chooser belongs to, so the
/// desktop can place the chooser over it and keep it in front.
///
/// TODO: Wayland windows have no identifier yet, so their choosers open as
/// independent windows. The portal needs a handle from the xdg-foreign
/// protocol, exported for the window's surface on winit's connection and kept
/// alive until the chooser closes; this needs the winit backend to export it.
fn parent_window(owner: &NativeWindow) -> String {
    match owner.window_handle().map(|handle| handle.as_raw()) {
        Ok(RawWindowHandle::Xlib(handle)) => x11_parent(handle.window),
        Ok(RawWindowHandle::Xcb(handle)) => x11_parent(handle.window.get().into()),
        _ => String::new(),
    }
}

fn x11_parent(window: u64) -> String {
    format!("x11:{window:x}")
}

async fn choose(chooser: &FileChooser, parent: &str) -> zbus::Result<FileChoice> {
    let connection = connection::Builder::session()?
        .internal_executor(false)
        .method_timeout(METHOD_TIMEOUT)
        .build()
        .await?;
    let sender = connection
        .unique_name()
        .ok_or_else(|| zbus::Error::Failure("the session bus assigned no name".into()))?;
    let expected = request_path(sender.as_str());

    // Subscribe before calling, since the portal may answer before the call's
    // reply arrives.
    let mut responses = responses(&connection, &expected).await?;
    let proxy = Proxy::new(&connection, SERVICE, PATH, FILE_CHOOSER).await?;
    let method = match chooser.mode {
        Mode::Open => "OpenFile",
        Mode::Save => "SaveFile",
    };
    let handle: OwnedObjectPath = proxy
        .call(method, &(parent, chooser.title.as_str(), options(chooser)))
        .await?;

    // Portals older than version 0.9 ignore the token and pick their own
    // path. They can answer before this subscription, but that only matters
    // for a chooser that closes immediately.
    if handle.as_str() != expected {
        responses = responses_for(&connection, &handle).await?;
    }

    let message = responses
        .next()
        .await
        .ok_or_else(|| zbus::Error::Failure("the portal closed the connection".into()))??;
    let (code, results): (u32, HashMap<String, OwnedValue>) = message.body().deserialize()?;

    match code {
        RESPONSE_SUCCESS => selected(&results),
        RESPONSE_CANCELLED => Ok(FileChoice::Cancelled),
        _ => Err(zbus::Error::Failure(format!(
            "the file chooser ended with response {code}"
        ))),
    }
}

/// Where the portal publishes a request made with [`TOKEN`] by `sender`:
/// the unique name without its colon, with dots replaced by underscores.
fn request_path(sender: &str) -> String {
    let sender = sender.trim_start_matches(':').replace('.', "_");
    format!("{PATH}/request/{sender}/{TOKEN}")
}

async fn responses(connection: &Connection, path: &str) -> zbus::Result<MessageStream> {
    responses_for(connection, &ObjectPath::try_from(path)?).await
}

async fn responses_for(
    connection: &Connection,
    path: &ObjectPath<'_>,
) -> zbus::Result<MessageStream> {
    let rule = MatchRule::builder()
        .msg_type(Type::Signal)
        .sender(SERVICE)?
        .path(path.clone())?
        .interface(REQUEST)?
        .member(RESPONSE)?
        .build();
    MessageStream::for_match_rule(rule, connection, None).await
}

fn options(chooser: &FileChooser) -> HashMap<&'static str, Value<'static>> {
    let mut options = HashMap::from([
        ("handle_token", Value::from(TOKEN)),
        ("modal", Value::from(true)),
    ]);
    let filters = filters(chooser);

    if let Some(first) = filters.first() {
        options.insert("current_filter", Value::from(first.clone()));
        options.insert("filters", Value::from(filters));
    }

    if let Some(directory) = &chooser.directory {
        options.insert(
            "current_folder",
            Value::from(path_bytes(directory.as_os_str())),
        );
    }

    // Opening a file starts in a directory only. Saving also suggests the
    // name, which the user may keep or replace.
    if chooser.mode == Mode::Save
        && let Some(file_name) = &chooser.file_name
    {
        options.insert("current_name", Value::from(file_name.clone()));
    }

    options
}

/// The portal's `a(sa(us))` filters: a name and its glob patterns.
fn filters(chooser: &FileChooser) -> Vec<(String, Vec<(u32, String)>)> {
    chooser
        .filters
        .iter()
        .map(|filter| {
            let patterns = filter
                .extensions
                .iter()
                .map(|extension| {
                    let glob = if extension == "*" {
                        extension.clone()
                    } else {
                        format!("*.{extension}")
                    };
                    (GLOB_PATTERN, glob)
                })
                .collect();
            (filter.name.clone(), patterns)
        })
        .collect()
}

/// A path as the portal's NUL-terminated byte string.
fn path_bytes(path: &OsStr) -> Vec<u8> {
    let mut bytes = path.as_bytes().to_vec();
    bytes.push(0);
    bytes
}

fn selected(results: &HashMap<String, OwnedValue>) -> zbus::Result<FileChoice> {
    let uris = results
        .get("uris")
        .ok_or_else(|| zbus::Error::Failure("the file chooser returned no file".into()))?;
    let uris = <Vec<String>>::try_from(uris.try_clone()?)?;

    // Nothing to open is what a cancelled chooser means, whatever the code.
    let Some(uri) = uris.first() else {
        return Ok(FileChoice::Cancelled);
    };

    file_path(uri)
        .map(FileChoice::Selected)
        .ok_or_else(|| zbus::Error::Failure(format!("the file chooser returned {uri}")))
}

/// The local path of a `file://` URI. Sandboxed applications receive paths
/// in the document portal's file system, which are local paths too.
fn file_path(uri: &str) -> Option<PathBuf> {
    url::Url::parse(uri).ok()?.to_file_path().ok()
}
