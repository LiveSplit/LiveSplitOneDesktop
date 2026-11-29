//! Request and response handling for file choosers and user-initiated screen
//! color selection via the desktop portal. Both subscribe before sending the
//! method call and keep the private connection alive until the user responds.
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
//! disconnects, which happens when the background task is dropped. It also
//! makes every request published under the connection's name this chooser's.
//!
//! The answer is a signal, so nothing fails on its own when the portal never
//! sends it. The runner withholds input from every window until the chooser
//! answers, so a portal that exits or is replaced while the chooser is open
//! ends the chooser as a failure instead of leaving the application blocked.
//!
//! Desktops without a portal get a reported failure rather than a toolkit
//! fallback. Every supported desktop ships one, and a fallback would need a
//! toolkit dependency or a helper process.

use crate::{
    BackgroundExecutor, BackgroundTask,
    graphics::color::editing::ColorValue,
    host::file_chooser::{ChooserFailure, FailureReason, FileChoice, FileChooser, Mode},
    platform::{backend::NativeWindow, desktop::screen_color::Answer},
};
use futures_lite::{
    StreamExt,
    stream::{self, Or},
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    collections::HashMap, ffi::OsStr, os::unix::ffi::OsStrExt, path::PathBuf, time::Duration,
};
use zbus::{
    Connection, MatchRule, Message, MessageStream, connection,
    message::Type,
    zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value},
};

mod save;
#[cfg(test)]
mod tests;

const SERVICE: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
const FILE_CHOOSER: &str = "org.freedesktop.portal.FileChooser";
const REQUEST: &str = "org.freedesktop.portal.Request";
const RESPONSE: &str = "Response";
/// The bus itself, which announces when the portal's name changes owner.
const BUS: &str = "org.freedesktop.DBus";
const BUS_PATH: &str = "/org/freedesktop/DBus";
const NAME_OWNER_CHANGED: &str = "NameOwnerChanged";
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
        choose_file(chooser, &parent)
            .await
            .unwrap_or_else(FileChoice::Failed)
    })
}

async fn choose_file(mut chooser: FileChooser, parent: &str) -> Result<FileChoice, ChooserFailure> {
    loop {
        let request = Request::start(Method::File(&chooser), parent).await?;
        let choice = request
            .answer(|code, results| save::complete_name(&chooser, answer(code, results)?, results))
            .await?;
        if let FileChoice::CreateNew(path) = &choice
            && save::needs_confirmation(path.clone()).await?
        {
            // Ask about the actual destination. The portal (and its
            // native overwrite prompt) only authorized the bare name.
            chooser.directory = path.parent().map(ToOwned::to_owned);
            chooser.file_name = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned());
            continue;
        }
        return Ok(choice);
    }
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

/// A chooser the portal took, and the signals that can end it.
struct Request {
    /// Holds the private connection, which closes the request when dropped.
    events: Or<MessageStream, MessageStream>,
    handle: OwnedObjectPath,
    /// The portal process that took the request, by the unique name an owner
    /// change reports when it goes away.
    portal: String,
}

enum Method<'a> {
    File(&'a FileChooser),
    PickColor,
}

pub(crate) fn pick_color(
    owner: &NativeWindow,
    executor: &BackgroundExecutor,
) -> BackgroundTask<Answer> {
    let parent = parent_window(owner);
    executor.spawn(async move {
        let request = Request::start(Method::PickColor, &parent)
            .await
            .map_err(|e| e.detail)?;
        request.answer(color_answer).await.map_err(|e| e.detail)
    })
}

fn color_answer(
    code: u32,
    results: &HashMap<String, OwnedValue>,
) -> Result<Option<ColorValue>, ChooserFailure> {
    if code == RESPONSE_CANCELLED {
        return Ok(None);
    }
    let err = |detail| ChooserFailure::new(FailureReason::Interrupted, detail);
    if code != RESPONSE_SUCCESS {
        return Err(err("the portal could not sample a color"));
    }
    let value = results
        .get("color")
        .ok_or_else(|| err("the portal returned no color"))?;
    let (r, g, b): (f64, f64, f64) = value
        .try_clone()
        .map_err(|_| err("invalid portal color"))?
        .try_into()
        .map_err(|_| err("expected three color channels"))?;
    if ![r, g, b].iter().all(|v| (0.0..=1.0).contains(v)) {
        return Err(err("screen color outside sRGB range"));
    }
    Ok(Some(ColorValue::new(r as f32, g as f32, b as f32, 1.0)))
}

impl Request {
    /// Errors before a successful method reply mean the portal was unavailable;
    /// malformed successful replies interrupt an interaction it already took.
    async fn start(method: Method<'_>, parent: &str) -> Result<Self, ChooserFailure> {
        let (responses, owner_changes, reply) = async {
            let connection = connection::Builder::session()?
                .internal_executor(false)
                .method_timeout(METHOD_TIMEOUT)
                .build()
                .await?;
            // Both subscriptions exist before the call, since the portal may answer,
            // or exit, before the call's reply arrives. The responses cover every
            // request namespace rather than only this sender's subtree: portals
            // before 0.9 publish numeric paths directly below /request. The exact
            // returned handle is still checked before accepting any response.
            let responses = signals(
                &connection,
                MatchRule::builder()
                    .msg_type(Type::Signal)
                    .sender(SERVICE)?
                    .path_namespace(REQUEST_NAMESPACE)?
                    .interface(REQUEST)?
                    .member(RESPONSE)?
                    .build(),
            )
            .await?;
            let owner_changes = signals(
                &connection,
                MatchRule::builder()
                    .msg_type(Type::Signal)
                    .sender(BUS)?
                    .path(BUS_PATH)?
                    .interface(BUS)?
                    .member(NAME_OWNER_CHANGED)?
                    .arg(0, SERVICE)?
                    .build(),
            )
            .await?;

            let reply = match method {
                Method::File(chooser) => {
                    let name = match chooser.mode {
                        Mode::Open => "OpenFile",
                        Mode::Save => "SaveFile",
                    };
                    connection
                        .call_method(
                            Some(SERVICE),
                            PATH,
                            Some(FILE_CHOOSER),
                            name,
                            &(parent, chooser.title.as_str(), options(chooser)),
                        )
                        .await?
                }
                Method::PickColor => {
                    let options =
                        HashMap::from([("handle_token", Value::from("livesplit_one_pick_color"))]);
                    connection
                        .call_method(
                            Some(SERVICE),
                            PATH,
                            Some("org.freedesktop.portal.Screenshot"),
                            "PickColor",
                            &(parent, options),
                        )
                        .await?
                }
            };
            Ok::<_, zbus::Error>((responses, owner_changes, reply))
        }
        .await
        .map_err(|error| ChooserFailure::new(FailureReason::Unavailable, error))?;

        // Owner changes before the reply, such as the bus starting the portal
        // for this call, name an earlier owner and are ignored.
        let (portal, handle) = reply_identity(&reply)?;

        Ok(Self {
            events: stream::or(responses, owner_changes),
            handle,
            portal,
        })
    }

    /// Wait for the user's answer, or for the portal to go away.
    async fn answer<T>(
        mut self,
        decode: impl Fn(u32, &HashMap<String, OwnedValue>) -> Result<T, ChooserFailure>,
    ) -> Result<T, ChooserFailure> {
        let interrupted = |error| ChooserFailure::new(FailureReason::Interrupted, error);

        while let Some(message) = self.events.next().await {
            let event = message.and_then(|message| Event::read(&message));

            if let Some(outcome) = decide(
                &event.map_err(interrupted)?,
                &self.handle,
                &self.portal,
                &decode,
            ) {
                return outcome;
            }
        }

        Err(interrupted(zbus::Error::Failure(
            "the session bus closed the connection".into(),
        )))
    }
}

/// Covers modern sender subtrees and the numeric handles of portals before 0.9.
const REQUEST_NAMESPACE: &str = "/org/freedesktop/portal/desktop/request";

/// A successful method reply means the interaction has begun even if its
/// metadata cannot be decoded. Keep that phase distinction in the error type.
fn reply_identity(reply: &Message) -> Result<(String, OwnedObjectPath), ChooserFailure> {
    let decode = || -> zbus::Result<_> {
        let portal = reply
            .header()
            .sender()
            .ok_or_else(|| zbus::Error::Failure("the portal's reply names no sender".into()))?
            .to_string();
        Ok((portal, reply.body().deserialize()?))
    };
    decode().map_err(|error| ChooserFailure::new(FailureReason::Interrupted, error))
}

async fn signals(connection: &Connection, rule: MatchRule<'_>) -> zbus::Result<MessageStream> {
    MessageStream::for_match_rule(rule, connection, None).await
}

/// A signal that may end the request.
#[derive(Debug)]
enum Event {
    /// A request of this connection answered.
    Response {
        request: OwnedObjectPath,
        code: u32,
        results: HashMap<String, OwnedValue>,
    },
    /// The portal's name changed owner, so the process that owned it before
    /// no longer does.
    PortalOwnerChanged { previous: String },
}

impl Event {
    fn read(message: &Message) -> zbus::Result<Self> {
        let header = message.header();

        if header
            .member()
            .is_some_and(|member| member.as_str() == NAME_OWNER_CHANGED)
        {
            let (_, previous, _): (String, String, String) = message.body().deserialize()?;
            return Ok(Self::PortalOwnerChanged { previous });
        }

        let request = header
            .path()
            .ok_or_else(|| zbus::Error::Failure("the portal answered without a path".into()))?
            .to_owned()
            .into();
        let (code, results) = message.body().deserialize()?;
        Ok(Self::Response {
            request,
            code,
            results,
        })
    }
}

/// How `event` ends the request at `handle` taken by `portal`, if it does.
fn decide<T>(
    event: &Event,
    handle: &ObjectPath<'_>,
    portal: &str,
    decode: impl FnOnce(u32, &HashMap<String, OwnedValue>) -> Result<T, ChooserFailure>,
) -> Option<Result<T, ChooserFailure>> {
    match event {
        Event::Response {
            request,
            code,
            results,
        } => (request.as_str() == handle.as_str()).then(|| decode(*code, results)),
        Event::PortalOwnerChanged { previous } => (previous == portal).then(|| {
            Err(ChooserFailure::new(
                FailureReason::Interrupted,
                "the desktop portal exited while the request was open",
            ))
        }),
    }
}

fn answer(code: u32, results: &HashMap<String, OwnedValue>) -> Result<FileChoice, ChooserFailure> {
    match code {
        RESPONSE_SUCCESS => selected(results),
        RESPONSE_CANCELLED => Ok(FileChoice::Cancelled),
        _ => Err(ChooserFailure::new(
            FailureReason::Interrupted,
            format_args!("the file chooser ended with response {code}"),
        )),
    }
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

fn selected(results: &HashMap<String, OwnedValue>) -> Result<FileChoice, ChooserFailure> {
    let interrupted = |detail| ChooserFailure::new(FailureReason::Interrupted, detail);
    let uris = results
        .get("uris")
        .ok_or_else(|| {
            interrupted(zbus::Error::Failure(
                "the file chooser returned no file".into(),
            ))
        })?
        .try_clone()
        .map_err(|error| interrupted(error.into()))?;
    let uris = <Vec<String>>::try_from(uris).map_err(|error| interrupted(error.into()))?;

    // Nothing to open is what a cancelled chooser means, whatever the code.
    let Some(uri) = uris.first() else {
        return Ok(FileChoice::Cancelled);
    };

    file_path(uri).map(FileChoice::Selected).ok_or_else(|| {
        ChooserFailure::new(
            FailureReason::NotLocal,
            format_args!("the file chooser returned {uri}"),
        )
    })
}

/// The local path of a `file://` URI. Sandboxed applications receive paths
/// in the document portal's file system, which are local paths too.
fn file_path(uri: &str) -> Option<PathBuf> {
    url::Url::parse(uri).ok()?.to_file_path().ok()
}
