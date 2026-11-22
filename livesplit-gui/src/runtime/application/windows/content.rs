//! Borrowed ordinary-window content, separate from application workflow effects.
//!
//! Content owns presentation and local input; the application owns desired-window
//! enumeration, close decisions and command effects. Callers release a mutable
//! content borrow before applying its returned update, since a command can remove
//! or replace that same content. Native identity checks remain with the runner.

use crate::{
    AccessibilityTreeState, EditingContext, FontContext, FrameRequest, GuiResult, ImeCursorArea,
    NativeSwitches, NativeTextBodies,
    graphics::{Canvas, WindowFrame},
    interaction::events::CursorIcon,
    widgets::{Event, LabelHit, RenderState, Update},
};
use accesskit::ActionRequest;
use dpi::LogicalSize;

/// UI-thread presentation and input queries for one logical window.
/// Shared queries do not borrow application workflows or native registry storage.
pub trait WindowPresentation {
    /// Query the painted widget tree without dispatching application input.
    /// Surfaces without widget captions have nothing to report.
    fn inspect_label(&mut self, _hit: LabelHit<'_>) {}

    /// An idle default requests neither continuous frames nor a deadline.
    fn frame_request(&self) -> FrameRequest {
        FrameRequest::default()
    }

    /// Paint at logical dimensions; return a requested logical window size only
    /// when content needs one. Fonts and canvas remain borrowed for this call.
    fn render(
        &mut self,
        canvas: &Canvas,
        fonts: &FontContext,
        width: f32,
        height: f32,
        state: RenderState,
    ) -> GuiResult<Option<LogicalSize<f64>>>;

    /// Full-window rendering with explicit surface history. By default every
    /// draw starts transparent. A renderer retaining scene layers may instead
    /// restore the old contents of this particular presentation buffer.
    fn render_frame(
        &mut self,
        frame: WindowFrame<'_>,
        fonts: &FontContext,
        width: f32,
        height: f32,
        state: RenderState,
    ) -> GuiResult<Option<LogicalSize<f64>>> {
        self.render(frame.cleared(), fonts, width, height, state)
    }

    /// Whether a currently focused editable control accepts native IME input.
    fn ime_allowed(&self) -> bool;

    /// Focused text-menu state, absent for non-text controls. This pure query
    /// carries no field text and must not read the native clipboard on frames.
    fn editing(&self) -> Option<EditingContext> {
        None
    }

    /// Logical caret geometry and input hints, absent when no input owns a caret.
    fn ime_cursor_area(&self) -> Option<ImeCursorArea>;

    /// The cursor for current content hover/focus; the default is the OS arrow.
    fn cursor_icon(&self) -> CursorIcon {
        CursorIcon::Default
    }

    /// Publish logical surface geometry after native resize. Return whether
    /// content changed; application adapters retain any wider redraw policy.
    fn resized(&mut self, _size: LogicalSize<f64>, _scale_factor: f64) -> bool {
        false
    }

    /// Synchronize logical geometry after a monitor scale change, independently
    /// of user resize policy. Return whether content changed.
    fn scale_factor_changed(&mut self, _size: LogicalSize<f64>, _scale_factor: f64) -> bool {
        false
    }

    /// Refresh cached chrome after the caller publishes its new appearance input.
    fn theme_changed(&mut self) {}

    /// Let the widget tree publish its painted toggles after a successful
    /// frame, on backends with native switches. Content forwards
    /// `switches.event()` to its root widget and ignores the update, without
    /// synchronizing application state. The default publishes nothing, so
    /// toggles keep painting their own track.
    fn present_native_switches(&mut self, _switches: NativeSwitches<'_>) {}

    /// Let the widget tree publish its painted text field bodies after a
    /// successful frame, on backends with a native text editor. Content
    /// forwards `bodies.event()` to its root widget and ignores the update,
    /// without synchronizing application state. The default publishes nothing,
    /// so no native editor ever attaches to this content's fields.
    fn present_native_text(&mut self, _bodies: NativeTextBodies<'_>) {}
}

/// Local results stay typed until the application's command boundary.
/// The optional native accessibility update is supplied by the content adapter;
/// a widget may have a separate fallible, windowless tree-building interface.
pub trait WindowContent: WindowPresentation {
    /// Owned local intent; it must not borrow this content or its caller.
    type Command;

    /// Handle input or an admitted frame without applying application commands.
    fn handle_event(&mut self, event: Event<'_>) -> Update<Self::Command>;

    /// Deliver a committed result after popup closure, independently of focus.
    fn popup_result(&mut self, result: &crate::PopupResult) -> Update<Self::Command> {
        self.handle_event(Event::PopupResult(result))
    }

    /// Route a resolved content path. The runtime rejects stale native instances
    /// before calling this method; missing local targets must be harmless.
    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> Update<Self::Command>;

    /// Publish an optional native tree after activation. `None` retains the last
    /// published tree; callers skip this work entirely while the adapter is idle.
    fn accessibility_update(
        &mut self,
        _title: &str,
        _fonts: &FontContext,
        _width: f32,
        _height: f32,
    ) -> Option<AccessibilityTreeState> {
        None
    }
}

// Borrowed application fixtures and simple applications can return their content
// directly; no allocation or separate owning wrapper is required by the runtime.
impl<T: WindowPresentation + ?Sized> WindowPresentation for &mut T {
    fn inspect_label(&mut self, hit: LabelHit<'_>) {
        (**self).inspect_label(hit);
    }

    fn frame_request(&self) -> FrameRequest {
        (**self).frame_request()
    }

    fn render(
        &mut self,
        canvas: &Canvas,
        fonts: &FontContext,
        width: f32,
        height: f32,
        state: RenderState,
    ) -> GuiResult<Option<LogicalSize<f64>>> {
        (**self).render(canvas, fonts, width, height, state)
    }

    fn render_frame(
        &mut self,
        frame: WindowFrame<'_>,
        fonts: &FontContext,
        width: f32,
        height: f32,
        state: RenderState,
    ) -> GuiResult<Option<LogicalSize<f64>>> {
        (**self).render_frame(frame, fonts, width, height, state)
    }

    fn ime_allowed(&self) -> bool {
        (**self).ime_allowed()
    }

    fn present_native_switches(&mut self, switches: NativeSwitches<'_>) {
        (**self).present_native_switches(switches);
    }

    fn present_native_text(&mut self, bodies: NativeTextBodies<'_>) {
        (**self).present_native_text(bodies);
    }

    fn ime_cursor_area(&self) -> Option<ImeCursorArea> {
        (**self).ime_cursor_area()
    }

    fn editing(&self) -> Option<EditingContext> {
        (**self).editing()
    }

    fn cursor_icon(&self) -> CursorIcon {
        (**self).cursor_icon()
    }

    fn resized(&mut self, size: LogicalSize<f64>, scale_factor: f64) -> bool {
        (**self).resized(size, scale_factor)
    }

    fn scale_factor_changed(&mut self, size: LogicalSize<f64>, scale_factor: f64) -> bool {
        (**self).scale_factor_changed(size, scale_factor)
    }

    fn theme_changed(&mut self) {
        (**self).theme_changed()
    }
}
impl<T: WindowContent + ?Sized> WindowContent for &mut T {
    type Command = T::Command;

    fn handle_event(&mut self, event: Event<'_>) -> Update<Self::Command> {
        (**self).handle_event(event)
    }

    fn popup_result(&mut self, result: &crate::PopupResult) -> Update<Self::Command> {
        (**self).popup_result(result)
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> Update<Self::Command> {
        (**self).handle_accessibility_action(path, request)
    }

    fn accessibility_update(
        &mut self,
        title: &str,
        fonts: &FontContext,
        width: f32,
        height: f32,
    ) -> Option<AccessibilityTreeState> {
        (**self).accessibility_update(title, fonts, width, height)
    }
}
