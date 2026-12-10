//! Per-window presentation, dirty-frame admission, caret, cursor and IME state.
//!
//! The runner supplies application drawing and native events; this module owns no
//! event loop or popup hierarchy. All state is UI-thread confined, including its
//! Rc window. Presentation keeps that window alive through resource teardown, and
//! the accessibility adapter is declared before the window, so it drops first.
//! IME synchronization sends geometry, hints and the focused field's excerpt;
//! secret fields share none of their text.

use crate::{
    NativeModalHost, WindowId, WindowKey, WindowLevel, WindowTheme,
    appearance::theme::{COMPACT_CONTROL_RADIUS, FOCUS_BORDER_WIDTH},
    graphics::{Color, Paint, Point, Rect, WindowFrame, drawing, text::TextAntialiasing},
    host::{file_chooser::ModalState, switch::Frame as NativeSwitchFrame, wake::WakeHandle},
    interaction::events::{
        CursorIcon, ElementState, ImeCursorArea, ImeHint, ImeSurrounding, ModifiersState,
        MouseButton, NavigationAvailability,
    },
    platform::{
        backend::NativeWindow,
        controls::{scroll_regions as scroll, switch, text_editor},
        desktop::{
            application::{Session as NativeApplication, WindowObserver as EditingObserver},
            preferences::{Monitor as PreferencesMonitor, WindowObserver},
        },
        input::{KeyInterpretation, PointerButtons},
        presentation::selected::{Presenter, RenderContext},
        windowing::{NativeWindowOps, handles::WindowHandle},
    },
    presentation::contracts::SurfaceOptions,
    runtime::application::{
        GuiResult, accessibility_bridge::AccessibilityWindowState, frame_clock::WindowFrameClock,
        windows::registry::RegisteredWindow,
    },
    text::editor::native::Frame as NativeTextFrame,
    widgets::overlays::tooltip::label::Hover,
};
use dpi::{LogicalPosition, LogicalSize};
use std::{cell::Cell, rc::Rc, time::Instant};

mod frame_admission;
mod ime;
mod pointer;
mod render_completion;

#[derive(Clone, Copy)]
pub(crate) struct HostedPopup {
    pub(crate) id: WindowId,
    /// The last modifier state the ordinary content saw before the popup took
    /// keyboard input. Releases can occur while it is covered by nested menus.
    pub(crate) owner_modifiers: ModifiersState,
}

/// Initial ownership and presentation settings for an already-created window.
///
/// The runner resolves platform policy before construction. Named fields keep
/// native transparency and pixel-alpha preservation distinct at the call sites;
/// this value owns no native handles or accessibility adapter.
pub(crate) struct WindowStateOptions {
    pub(crate) owner: Option<WindowKey>,
    pub(crate) modal: bool,
    pub(crate) title: String,
    pub(crate) theme: Option<WindowTheme>,
    pub(crate) window_level: WindowLevel,
    pub(crate) transparent: bool,
    pub(crate) preserve_alpha: bool,
    pub(crate) text_antialiasing: TextAntialiasing,
}

/// Feedback drawn after the content so pointer tracking never changes keyboard focus.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum DropIndicator {
    Caret(Rect, Color),
    File(Rect, Color),
}

pub(crate) struct WindowState {
    // Drop the native accessibility adapter before releasing its window handle.
    pub(crate) accessibility: Option<AccessibilityWindowState>,
    // Remove the native callback while this window and its UI thread are alive.
    _preference_observer: Option<WindowObserver>,
    // Restore the view's responder chain while its native window is still alive.
    editing_observer: Option<EditingObserver>,
    pub(crate) owner: Option<WindowKey>,
    pub(crate) modal: bool,
    // Native scrolling for this window's viewports. It registers them with
    // the runner's shared wheel input, whose monitor outlives any one window.
    // The regions themselves belong to widgets.
    pub(crate) scroll_host: scroll::Host,
    // Native switches over this window's toggles. Their views are subviews of
    // the window's own view, so the host drops before the window does.
    pub(crate) switch_host: switch::Host,
    // Scratch buffer the widget tree fills after each successful paint.
    pub(crate) native_switch_frame: NativeSwitchFrame,
    // Native text views over this window's fields. They are subviews of the
    // window's own view too, so the host drops before the window does.
    pub(crate) text_editor: text_editor::Host,
    // Scratch buffer of painted text bodies, like `native_switch_frame`.
    pub(crate) native_text_frame: NativeTextFrame,
    // Lets native text callbacks, which AppKit runs without any winit event,
    // schedule the runner drain that delivers their edits.
    wake: WakeHandle,
    pub(crate) window: WindowHandle,
    pub(crate) presenter: Presenter,
    pub(crate) redraw_pending: Cell<bool>,
    pub(crate) occluded: bool,
    pub(crate) current_title: String,
    pub(crate) current_theme: Option<WindowTheme>,
    /// The level last applied to the native window. Shared with this
    /// window's `NativeModalHost`, which restores it after a native modal.
    pub(crate) current_window_level: Rc<Cell<WindowLevel>>,
    pub(crate) size: (u32, u32),
    pub(crate) scale_factor: f64,
    pub(crate) frame_clock: WindowFrameClock,
    current_cursor_icon: CursorIcon,
    pub(crate) current_cursor_position: Option<Point>,
    pub(crate) drop_indicator: Option<DropIndicator>,
    pub(crate) label_tooltip: Hover,
    pub(crate) navigation: NavigationAvailability,
    pub(crate) modifiers: ModifiersState,
    pointer_buttons: PointerButtons,
    pub(crate) key_interpretation: KeyInterpretation,
    /// The popup whose keyboard input is hosted by this ordinary window, on
    /// backends that keep its native focus while showing interactive popups.
    pub(crate) hosted_popup: Option<HostedPopup>,
    ime: ime::State,
}

impl RegisteredWindow for WindowState {
    type NativeId = WindowId;

    fn native_id(&self) -> WindowId {
        self.id()
    }
}

impl WindowState {
    /// A handle content may keep to show native modals for this window,
    /// which block input to every window through the runner's `modal`.
    pub(crate) fn modal_host(&self, modal: ModalState) -> NativeModalHost {
        NativeModalHost::new(
            self.window.native(),
            self.current_window_level.clone(),
            modal,
        )
    }

    pub(crate) fn new(
        context: &RenderContext,
        window: WindowHandle,
        options: WindowStateOptions,
        accessibility: Option<AccessibilityWindowState>,
        preferences: &PreferencesMonitor,
        scroll_input: &scroll::Input,
        wake: WakeHandle,
    ) -> GuiResult<Self> {
        let presenter = context.create_presenter(
            window.native().clone(),
            SurfaceOptions {
                transparent: options.transparent,
                preserve_alpha: options.preserve_alpha,
                text_antialiasing: options.text_antialiasing,
            },
        )?;

        let mut state = Self {
            accessibility,
            _preference_observer: preferences.observe_window(window.native().clone()),
            editing_observer: None,
            owner: options.owner,
            modal: options.modal,
            scale_factor: window.scale_factor(),
            scroll_host: scroll::Host::new(scroll_input, window.native()),
            switch_host: switch::Host::new(window.native()),
            native_switch_frame: NativeSwitchFrame::default(),
            text_editor: text_editor::Host::new(),
            native_text_frame: NativeTextFrame::default(),
            wake,
            window,
            presenter,
            redraw_pending: Cell::new(false),
            occluded: false,
            current_title: options.title,
            current_theme: options.theme,
            current_window_level: Rc::new(Cell::new(options.window_level)),
            size: (0, 0),
            frame_clock: WindowFrameClock::new(Instant::now(), preferences.caret_blink()),
            current_cursor_icon: CursorIcon::Default,
            current_cursor_position: None,
            drop_indicator: None,
            label_tooltip: Hover::default(),
            navigation: NavigationAvailability::default(),
            modifiers: ModifiersState::empty(),
            pointer_buttons: PointerButtons::default(),
            key_interpretation: KeyInterpretation::default(),
            hosted_popup: None,
            ime: ime::State::default(),
        };

        let size = state.window.surface_size();
        state.resize_render_targets(size.width, size.height)?;
        Ok(state)
    }

    /// A popup's window state. `transparent` popups present with per-pixel
    /// alpha, so a native material behind the window can show through.
    pub(crate) fn for_popup(
        context: &RenderContext,
        window: WindowHandle,
        accessibility: Option<AccessibilityWindowState>,
        transparent: bool,
        preferences: &PreferencesMonitor,
        scroll_input: &scroll::Input,
        wake: WakeHandle,
    ) -> GuiResult<Self> {
        Self::new(
            context,
            window,
            WindowStateOptions {
                owner: None,
                modal: false,
                title: String::new(),
                theme: None,
                window_level: WindowLevel::AlwaysOnTop,
                transparent,
                preserve_alpha: true,
                // Popups are opaque and shown at native resolution.
                text_antialiasing: TextAntialiasing::Subpixel,
            },
            accessibility,
            preferences,
            scroll_input,
            wake,
        )
    }

    pub(crate) fn id(&self) -> WindowId {
        self.window.id()
    }

    /// Ordinary and popup input share backend button interpretation. Keep this
    /// state through blur because a context-menu press can transfer focus before
    /// the matching release. Window teardown discards the pair automatically.
    pub(crate) fn mouse_button(&mut self, state: ElementState, button: MouseButton) -> MouseButton {
        self.pointer_buttons
            .translate(state, button, self.modifiers)
    }

    pub(crate) fn set_navigation(&mut self, availability: NavigationAvailability) {
        self.navigation = availability;
        if let Some(observer) = &self.editing_observer {
            observer.set_navigation(availability);
        }
    }

    pub(crate) fn observe_editing(&mut self, application: &NativeApplication) -> GuiResult<()> {
        if self.editing_observer.is_none() {
            self.editing_observer = application.observe_window(self.window.native())?;
        }

        Ok(())
    }

    /// Apply the toggle tracks the widget tree published after the frame that
    /// just painted. Reusing the scratch buffer keeps steady frames free of
    /// allocation once its capacity covers the window's toggles.
    pub(crate) fn present_native_switches(&mut self) {
        let projections = self.native_switch_frame.projections();
        let result = self.switch_host.present(projections);
        projections.clear();

        match result {
            // A newly mounted switch replaces the toggle's painted track, which
            // the toggle only stops painting on its next frame.
            Ok(true) => self.request_redraw(),
            Ok(false) => {}
            Err(error) => crate::diagnostics::report(format_args!(
                "Could not present AppKit switches: {error}"
            )),
        }
    }

    pub(crate) fn request_redraw(&self) {
        frame_admission::request_redraw(&self.redraw_pending, || {
            self.window.native().request_redraw()
        });
    }

    pub(crate) fn can_render(&self) -> bool {
        frame_admission::can_render(self.size, self.occluded, || {
            self.window.native().is_minimized()
        })
    }

    pub(crate) fn animation_deadline(&self, animation: bool, now: Instant) -> Option<Instant> {
        self.frame_clock.animation_deadline(
            animation,
            || self.can_render(),
            &self.redraw_pending,
            || self.presenter.is_frame_paced(),
            now,
        )
    }

    pub(crate) fn begin_redraw(&mut self) -> GuiResult<bool> {
        // Split field borrows here and in queue_ready_redraw so the presenter
        // stays mutable while native window observations remain lazy. Capturing
        // the whole self in both callbacks would overlap those borrows.
        let Self {
            redraw_pending,
            size,
            occluded,
            window,
            presenter,
            ..
        } = self;
        frame_admission::begin_redraw(
            redraw_pending,
            || frame_admission::can_render(*size, *occluded, || window.native().is_minimized()),
            || presenter.frame_ready(),
        )
    }

    pub(crate) fn queue_ready_redraw(&mut self) -> GuiResult<()> {
        let Self {
            redraw_pending,
            size,
            occluded,
            window,
            presenter,
            ..
        } = self;
        frame_admission::queue_ready_redraw(
            redraw_pending,
            || frame_admission::can_render(*size, *occluded, || window.native().is_minimized()),
            || presenter.frame_ready(),
            || window.native().request_redraw(),
        )
    }

    pub(crate) fn resize_render_targets(&mut self, width: u32, height: u32) -> GuiResult<()> {
        self.presenter.resize(width, height)?;
        self.size = (width, height);
        Ok(())
    }

    pub(crate) fn render(
        &mut self,
        draw: impl FnOnce(WindowFrame<'_>, f32, f32, bool) -> GuiResult<Option<LogicalSize<f64>>>,
    ) -> GuiResult<Option<LogicalSize<f64>>> {
        let (width, height) = self.size;

        if width == 0 || height == 0 {
            return Ok(None);
        }

        let caret_visible = self.caret_is_visible();
        let scale = self.scale_factor as f32;
        let result = self.presenter.render_frame(|canvas, age| {
            // Save/restore also isolates clips and transforms left by application code.
            // GPU swap-chain surfaces persist across frames, unlike a temporary raster wrapper.
            let saved = canvas.save();
            canvas.reset_matrix();
            canvas.scale((scale, scale));

            let result = draw(
                WindowFrame::new(canvas, age),
                width as f32 / scale,
                height as f32 / scale,
                caret_visible,
            );

            canvas.restore_to_count(saved);
            if let Some(indicator) = self.drop_indicator {
                // Native drags can hover over inactive windows. Paint the
                // steady destination feedback above their ordinary content.
                let saved = canvas.save();
                canvas.reset_matrix();
                canvas.scale((scale, scale));
                match indicator {
                    DropIndicator::Caret(rect, color) => {
                        let mut paint = Paint::default();
                        paint.set_color(color);
                        canvas.draw_rect(rect, &paint);
                    }
                    DropIndicator::File(rect, color) => drawing::draw_control_outline(
                        canvas,
                        rect,
                        COMPACT_CONTROL_RADIUS,
                        FOCUS_BORDER_WIDTH,
                        color,
                    ),
                }
                canvas.restore_to_count(saved);
            }
            result
        });
        render_completion::finish(
            result,
            &self.redraw_pending,
            &mut self.frame_clock,
            caret_visible,
            Instant::now,
        )
    }

    pub(crate) fn reset_caret_blink(&mut self) {
        self.frame_clock.reset_caret_blink(Instant::now());
    }

    fn caret_is_visible(&self) -> bool {
        self.frame_clock.caret_is_visible_at(Instant::now())
    }

    pub(crate) fn next_caret_toggle_at(&self, now: Instant) -> Option<Instant> {
        self.frame_clock.next_caret_toggle_at(now)
    }

    pub(crate) fn sync_cursor_icon(&mut self, cursor_icon: CursorIcon) {
        if cursor_icon == self.current_cursor_icon {
            return;
        }

        self.window.native().set_cursor(cursor_icon);
        self.current_cursor_icon = cursor_icon;
    }

    pub(crate) const RETAINED_TEXT_STORE: bool = NativeWindow::RETAINED_TEXT_STORE;

    pub(crate) fn pending_native_edit(&self) -> bool {
        self.text_editor.pending()
            || self
                .window
                .native()
                .retained_text_service()
                .is_some_and(|s| s.pending())
    }

    pub(crate) fn next_native_edit(&self) -> Option<crate::text::editor::native::Edit> {
        self.text_editor
            .drain()
            .or_else(|| self.window.native().retained_text_service()?.drain())
    }

    pub(crate) fn finish_native_composition(&self) {
        if let Some(service) = self.window.native().retained_text_service() {
            service.finish();
        }
        self.text_editor.finish_composition();
    }

    pub(crate) fn sync_retained_text_service(
        &self,
        editing: Option<&crate::EditingContext>,
        geometry: Option<&NativeWindow>,
    ) {
        let native = self.window.native();
        if let Some(service) = native.retained_text_service() {
            service.sync(editing.filter(|_| native.has_focus()), geometry, &self.wake);
        }
    }

    pub(crate) fn sync_ime_allowed(&mut self, allowed: bool, hint: ImeHint) {
        if Self::RETAINED_TEXT_STORE {
            return;
        }
        let window = &self.window;
        let hint = hint & NativeWindow::IME_HINTS;
        self.ime.sync_allowed(allowed, hint, |request| {
            window.native().request_ime_update(request)
        });
    }

    /// Give the focused field's native body the editing lease, or take it
    /// back and resume winit's input method for retained input.
    ///
    /// `editing` is the focused editor's publication; only one with a native
    /// candidate in a focused window, an existing session or a native drop takes the
    /// lease. The root input method is disabled first, and the editor attaches
    /// only once the platform acknowledged that, so the root view and the
    /// native field never both interpret the key that starts a composition.
    pub(crate) fn sync_text_editor(
        &mut self,
        editing: Option<crate::EditingContext>,
        allowed: bool,
        hint: ImeHint,
    ) {
        let was_active = self.text_editor.active();
        if let Some(editing) = &editing
            && let Some(candidate) = &editing.native
            && (was_active
                || candidate
                    .activity
                    .get()
                    .can_begin_editing(self.window.native().has_focus()))
        {
            let already_mounted = candidate.activity.get().is_editing();
            self.sync_ime_allowed(false, ImeHint::NONE);
            if self.ime.is_disabled() {
                match self.text_editor.sync(
                    self.window.native(),
                    &editing.target,
                    candidate,
                    &self.wake,
                ) {
                    Ok(true) => {
                        if !already_mounted {
                            self.request_redraw();
                        }
                        return;
                    }
                    Ok(false) => {}
                    Err(error) => crate::diagnostics::report(format_args!(
                        "Could not attach AppKit text editor: {error}"
                    )),
                }
            }
        }

        self.text_editor.detach();
        self.sync_ime_allowed(allowed, hint);
        self.sync_retained_text_service(editing.as_ref().filter(|_| allowed), None);
        if was_active {
            self.request_redraw();
        }
    }

    /// Apply the text bodies the content published after the frame that just
    /// painted, mounting or moving their native views.
    pub(crate) fn present_native_text(&mut self) {
        #[cfg(native_text)]
        self.native_text_frame
            .documents
            .present(self.window.native(), &self.wake);
        let projections = self.native_text_frame.projections();
        let result = self
            .text_editor
            .present(self.window.native(), &self.wake, projections);
        projections.clear();

        match result {
            Ok(true) => self.request_redraw(),
            Ok(false) => {}
            Err(error) => {
                crate::diagnostics::report(format_args!("Could not present AppKit text: {error}"))
            }
        }
    }

    /// Steer the input method to the focused caret and share its field's
    /// excerpt. Content without one shares an empty excerpt.
    pub(crate) fn sync_ime_cursor_area(
        &mut self,
        area: Option<(LogicalPosition<f64>, LogicalSize<f64>)>,
        surrounding: Option<Rc<ImeSurrounding>>,
    ) {
        // The native field is the input client while it edits; the root view's
        // input method is off and must not be steered by retained geometry.
        if self.text_editor.active() {
            return;
        }

        let window = &self.window;
        self.ime
            .sync_cursor_area(area, |request| window.native().request_ime_update(request));
        self.ime.sync_surrounding(surrounding, |request| {
            window.native().request_ime_update(request)
        });
    }
}

pub(crate) fn sanitize_ime_cursor_area(
    area: ImeCursorArea,
) -> Option<(LogicalPosition<f64>, LogicalSize<f64>)> {
    let x = area.position.x as f64;
    let y = area.position.y as f64;
    let width = area.size.0 as f64;
    let height = area.size.1 as f64;

    if !x.is_finite()
        || !y.is_finite()
        || !width.is_finite()
        || !height.is_finite()
        || width < 0.0
        || height < 0.0
        || x.abs() > 1_000_000.0
        || y.abs() > 1_000_000.0
        || width > 1_000_000.0
        || height > 1_000_000.0
    {
        return None;
    }

    Some((LogicalPosition::new(x, y), LogicalSize::new(width, height)))
}
