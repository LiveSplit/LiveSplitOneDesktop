//! Per-window presentation, dirty-frame admission, caret, cursor and IME state.
//!
//! The runner supplies application drawing and native events; this module owns no
//! event loop or popup hierarchy. All state is UI-thread confined, including its
//! Rc window. Presentation keeps that window alive through resource teardown, and
//! the accessibility adapter is declared before the window, so it drops first.
//! IME synchronization sends geometry and hints without surrounding editor text.

use crate::application::window_registry::RegisteredWindow;
use skia_safe::{Canvas, Color, Point};
use std::{cell::Cell, rc::Rc, time::Instant};
use winit::{
    cursor::{Cursor, CursorIcon},
    dpi::{LogicalPosition, LogicalSize, Position, Size},
    keyboard::ModifiersState,
    window::{
        ImeCapabilities, ImeEnableRequest, ImeHint, ImePurpose, ImeRequest, ImeRequestData, Theme,
        Window, WindowId, WindowLevel,
    },
};

use crate::{
    application::{
        GuiResult, ImeCursorArea, WindowKey, accessibility_bridge::AccessibilityWindowState,
        frame_clock::WindowFrameClock,
    },
    rendering::{Presenter, RenderContext},
};

mod frame_admission;
mod render_completion;

/// Initial ownership and presentation settings for an already-created window.
///
/// The runner resolves platform policy before construction. Named fields keep
/// native transparency and pixel-alpha preservation distinct at the call sites;
/// this value owns no native handles or accessibility adapter.
pub(crate) struct WindowStateOptions {
    pub(crate) owner: Option<WindowKey>,
    pub(crate) modal: bool,
    pub(crate) title: String,
    pub(crate) theme: Option<Theme>,
    pub(crate) window_level: WindowLevel,
    pub(crate) transparent: bool,
    pub(crate) preserve_alpha: bool,
}

pub(crate) struct WindowState {
    // Drop the native accessibility adapter before releasing its window handle.
    pub(crate) accessibility: Option<AccessibilityWindowState>,
    pub(crate) owner: Option<WindowKey>,
    pub(crate) modal: bool,
    pub(crate) window: Rc<dyn Window>,
    pub(crate) presenter: Presenter,
    pub(crate) redraw_pending: Cell<bool>,
    pub(crate) occluded: bool,
    pub(crate) current_title: String,
    pub(crate) current_theme: Option<Theme>,
    pub(crate) current_window_level: WindowLevel,
    pub(crate) size: (u32, u32),
    pub(crate) scale_factor: f64,
    pub(crate) frame_clock: WindowFrameClock,
    current_cursor_icon: CursorIcon,
    pub(crate) current_cursor_position: Option<Point>,
    pub(crate) modifiers: ModifiersState,
    current_ime_allowed: Option<(bool, ImeHint)>,
    current_ime_cursor_area: Option<(f64, f64, f64, f64)>,
}

impl RegisteredWindow for WindowState {
    type NativeId = WindowId;

    fn native_id(&self) -> WindowId {
        self.id()
    }
}

impl WindowState {
    pub(crate) fn new(
        context: &RenderContext,
        window: Rc<dyn Window>,
        options: WindowStateOptions,
        accessibility: Option<AccessibilityWindowState>,
    ) -> GuiResult<Self> {
        let presenter = context.create_presenter(
            window.clone(),
            options.transparent,
            options.preserve_alpha,
        )?;

        let mut state = Self {
            accessibility,
            owner: options.owner,
            modal: options.modal,
            scale_factor: window.scale_factor(),
            window,
            presenter,
            redraw_pending: Cell::new(false),
            occluded: false,
            current_title: options.title,
            current_theme: options.theme,
            current_window_level: options.window_level,
            size: (0, 0),
            frame_clock: WindowFrameClock::new(Instant::now()),
            current_cursor_icon: CursorIcon::Default,
            current_cursor_position: None,
            modifiers: ModifiersState::empty(),
            current_ime_allowed: None,
            current_ime_cursor_area: None,
        };

        let size = state.window.surface_size();
        state.resize_render_targets(size.width, size.height)?;
        Ok(state)
    }

    pub(crate) fn for_popup(context: &RenderContext, window: Rc<dyn Window>) -> GuiResult<Self> {
        Self::new(
            context,
            window,
            WindowStateOptions {
                owner: None,
                modal: false,
                title: String::new(),
                theme: None,
                window_level: WindowLevel::AlwaysOnTop,
                transparent: false,
                preserve_alpha: true,
            },
            None,
        )
    }

    pub(crate) fn id(&self) -> WindowId {
        self.window.id()
    }

    pub(crate) fn request_redraw(&self) {
        frame_admission::request_redraw(&self.redraw_pending, || self.window.request_redraw());
    }

    pub(crate) fn can_render(&self) -> bool {
        frame_admission::can_render(self.size, self.occluded, || self.window.is_minimized())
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
            || frame_admission::can_render(*size, *occluded, || window.is_minimized()),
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
            || frame_admission::can_render(*size, *occluded, || window.is_minimized()),
            || presenter.frame_ready(),
            || window.request_redraw(),
        )
    }

    pub(crate) fn resize_render_targets(&mut self, width: u32, height: u32) -> GuiResult<()> {
        self.presenter.resize(width, height)?;
        self.size = (width, height);
        Ok(())
    }

    pub(crate) fn render(
        &mut self,
        draw: impl FnOnce(&Canvas, f32, f32, bool) -> GuiResult<Option<LogicalSize<f64>>>,
    ) -> GuiResult<Option<LogicalSize<f64>>> {
        let (width, height) = self.size;

        if width == 0 || height == 0 {
            return Ok(None);
        }

        let caret_visible = self.caret_is_visible();
        let scale = self.scale_factor as f32;
        let result = self.presenter.render(|canvas| {
            // Save/restore also isolates clips and transforms left by application code.
            // GPU swap-chain surfaces persist across frames, unlike a temporary raster wrapper.
            let saved = canvas.save();
            canvas.reset_matrix();
            canvas.clear(Color::TRANSPARENT);
            canvas.scale((scale, scale));
            let result = draw(
                canvas,
                width as f32 / scale,
                height as f32 / scale,
                caret_visible,
            );
            canvas.restore_to_count(saved);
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

    pub(crate) fn next_caret_toggle_at(&self, now: Instant) -> Instant {
        self.frame_clock.next_caret_toggle_at(now)
    }

    pub(crate) fn sync_cursor_icon(&mut self, cursor_icon: CursorIcon) {
        if cursor_icon == self.current_cursor_icon {
            return;
        }

        self.window.set_cursor(Cursor::Icon(cursor_icon));
        self.current_cursor_icon = cursor_icon;
    }

    pub(crate) fn sync_ime_allowed(&mut self, ime_allowed: bool, hint: ImeHint) {
        let state = (ime_allowed, hint);

        if self.current_ime_allowed == Some(state) {
            return;
        }

        // Newer winit versions atomically apply IME state through request objects instead of
        // piecemeal setters. Include the focused input's privacy hints even when
        // both the old and new fields allow IME. Update an active session rather
        // than re-enabling it, which would fail and could interrupt composition.
        // Do not advertise surrounding-text capabilities: the existing editable
        // value, especially a credential, must never be sent back to the IME.
        let request = if ime_allowed {
            let (position, size) = self
                .current_ime_cursor_area
                .map(|(x, y, width, height)| {
                    (
                        Position::Logical(LogicalPosition::new(x, y)),
                        Size::Logical(LogicalSize::new(width, height)),
                    )
                })
                .unwrap_or_else(|| {
                    (
                        Position::Logical(LogicalPosition::new(0.0, 0.0)),
                        Size::Logical(LogicalSize::new(0.0, 0.0)),
                    )
                });
            let capabilities = ImeCapabilities::new()
                .with_hint_and_purpose()
                .with_cursor_area();
            let request_data = ImeRequestData::default()
                .with_hint_and_purpose(hint, ImePurpose::Normal)
                .with_cursor_area(position, size);

            if self.current_ime_allowed.is_some_and(|(allowed, _)| allowed) {
                ImeRequest::Update(request_data)
            } else {
                ImeRequest::Enable(
                    ImeEnableRequest::new(capabilities, request_data)
                        .expect("cursor area + hint/purpose should satisfy IME enable request"),
                )
            }
        } else {
            ImeRequest::Disable
        };

        let _ = self.window.request_ime_update(request);
        self.current_ime_allowed = Some(state);
    }

    pub(crate) fn sync_ime_cursor_area(
        &mut self,
        area: Option<(LogicalPosition<f64>, LogicalSize<f64>)>,
    ) {
        let cache_value = area
            .as_ref()
            .map(|(position, size)| (position.x, position.y, size.width, size.height));

        if self.current_ime_cursor_area == cache_value {
            return;
        }

        if let Some((position, size)) = area {
            let _ = self.window.request_ime_update(ImeRequest::Update(
                ImeRequestData::default()
                    .with_cursor_area(Position::Logical(position), Size::Logical(size)),
            ));
        }

        self.current_ime_cursor_area = cache_value;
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
