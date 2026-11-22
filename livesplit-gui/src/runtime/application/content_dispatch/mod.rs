//! Delivers content notifications, then applies their owned application results.
//!
//! Native event ordering, identity and modal guards remain in the runner. These
//! UI-thread entry points also support windowless tests of real application
//! boundaries. A missing logical key produces an empty update.

use crate::{
    Window, WindowKey,
    accesskit::ActionRequest,
    interaction::events::CursorIcon,
    runtime::application::{Application, WindowContent, WindowPresentation},
    widgets::{Event, RenderState, Update},
};
use dpi::LogicalSize;

#[cfg(test)]
mod tests;

/// Finish event handling and release the content borrow before applying effects.
pub fn dispatch_window_event<A: Application>(
    app: &mut A,
    key: WindowKey,
    event: Event<'_>,
) -> bool {
    let update = app
        .content_mut(key)
        .map(|mut content| content.handle_event(event))
        .unwrap_or_else(Update::none);
    app.apply_window_update(update)
}

/// Run the post-paint presentation pass of one window's content. It reaches
/// the widget tree through presentation, not input dispatch, so no update is
/// applied and no application synchronization runs.
pub(crate) fn present_native_switches<A: Application>(
    app: &mut A,
    key: WindowKey,
    frame: &crate::host::switch::Frame,
) {
    if let Some(mut content) = app.content_mut(key) {
        content.present_native_switches(crate::NativeSwitches(frame));
    }
}

/// Run the post-paint text-body pass of one window's content, like
/// `present_native_switches`.
pub(crate) fn present_native_text<A: Application>(
    app: &mut A,
    key: WindowKey,
    frame: &crate::text::editor::native::Frame,
) {
    if let Some(mut content) = app.content_mut(key) {
        content.present_native_text(crate::NativeTextBodies(frame));
    }
}

pub(crate) fn frame_request<A: Application>(app: &A, key: WindowKey) -> crate::FrameRequest {
    app.content(key)
        .map(WindowPresentation::frame_request)
        .unwrap_or_default()
}

pub(crate) fn ime_allowed<A: Application>(app: &A, key: WindowKey) -> bool {
    app.content(key)
        .is_some_and(WindowPresentation::ime_allowed)
}

pub(crate) fn ime_cursor_area<A: Application>(
    app: &A,
    key: WindowKey,
) -> Option<crate::ImeCursorArea> {
    app.content(key)
        .and_then(WindowPresentation::ime_cursor_area)
}

pub(crate) fn cursor_icon<A: Application>(app: &A, key: WindowKey) -> CursorIcon {
    app.content(key)
        .map_or(CursorIcon::Default, WindowPresentation::cursor_icon)
}

pub(crate) fn render<A: Application>(
    app: &mut A,
    key: WindowKey,
    canvas: crate::graphics::WindowFrame<'_>,
    fonts: &crate::FontContext,
    width: f32,
    height: f32,
    state: RenderState,
) -> crate::GuiResult<Option<LogicalSize<f64>>> {
    if let Some(mut content) = app.content_mut(key) {
        content.render_frame(canvas, fonts, width, height, state)
    } else {
        canvas.cleared();
        Ok(None)
    }
}

pub(crate) fn resized<A: Application>(
    app: &mut A,
    key: WindowKey,
    size: LogicalSize<f64>,
    scale_factor: f64,
) {
    if let Some(mut content) = app.content_mut(key) {
        // Native resize paths always redraw the owner. Content adapters retain
        // application-wide invalidation when shared layout changes as well.
        content.resized(size, scale_factor);
    }
}

pub(crate) fn scale_factor_changed<A: Application>(
    app: &mut A,
    key: WindowKey,
    size: LogicalSize<f64>,
    scale_factor: f64,
) {
    if let Some(mut content) = app.content_mut(key) {
        content.scale_factor_changed(size, scale_factor);
    }
}

pub(crate) fn accessibility_update<A: Application>(
    app: &mut A,
    key: WindowKey,
    window: &Window,
    fonts: &crate::FontContext,
    width: f32,
    height: f32,
) -> Option<crate::AccessibilityTreeState> {
    app.content_mut(key)
        .and_then(|mut content| content.accessibility_update(&window.title(), fonts, width, height))
}

/// Finish the content borrow before applying a result's application command.
pub fn dispatch_popup_result<A: Application>(
    app: &mut A,
    key: WindowKey,
    result: &crate::PopupResult,
) -> bool {
    let update = app
        .content_mut(key)
        .map(|mut content| content.popup_result(result))
        .unwrap_or_else(Update::none);
    app.apply_window_update(update)
}

/// The caller validates the native instance and resolves its current node path.
pub fn dispatch_accessibility_action<A: Application>(
    app: &mut A,
    key: WindowKey,
    path: &[usize],
    request: &ActionRequest,
) -> bool {
    let update = app
        .content_mut(key)
        .map(|mut content| content.handle_accessibility_action(path, request))
        .unwrap_or_else(Update::none);
    app.apply_window_update(update)
}
