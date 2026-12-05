//! Borrowed popup content: local input, sizing and paint contracts.
//!
//! The window layer owns native placement, focus handoff, owner-event dismissal
//! and child identity. Implementations receive popup-local logical coordinates and
//! report effects without creating native windows. Borrowing this interface keeps
//! concrete storage and teardown with the owner; it requires no additional box.

pub(crate) mod color_picker;
pub(crate) mod dropdown;
pub(crate) mod menu;
pub(crate) mod menu_pointer;
pub(crate) mod panel;
pub(crate) mod text_input_context_menu;
pub(crate) mod tooltip;

use crate::{
    AccessibilityBuilder, ClickSettings, EditingContext, FontContext, GuiResult, ImeCursorArea,
    Window,
    accesskit::{ActionRequest, NodeId},
    appearance::theme::Appearance,
    graphics::{Canvas, Color, Point},
    interaction::events::{
        CursorIcon, ElementState, Ime, KeyEvent, ModifiersState, MouseButton, MouseScrollDelta,
        ScrollSource, TouchPhase,
    },
    popup::{PopupUpdate, drawing::material::PopupSurface},
    text::editor::{
        EditCommand, KillBuffer, TextInputContextMenuLabelsHandle,
        native::{Edit as NativeTextEdit, Frame as NativeTextFrame},
    },
    widgets::Event,
};
use dpi::LogicalSize;
use std::time::Instant;

/// Read-only data for one popup paint. Fonts remain a separately borrowed service;
/// these inputs cannot create windows, publish effects or schedule frames.
pub(crate) struct PopupPaintInputs<'a> {
    pub(crate) chrome: crate::popup::PopupChrome,
    pub appearance: Appearance,
    /// Whether a native material (macOS glass, Windows acrylic) shows behind
    /// the window this frame: the backend installed one and the presenter
    /// shows what lies behind transparent pixels. Content then leaves its
    /// panel to the material (see `material`).
    pub material: bool,
    // Only the custom text context menu reads the labels.
    #[cfg_attr(
        native_text,
        allow(dead_code, reason = "native text editing has no custom context menu")
    )]
    pub(crate) text_input_menu_labels: &'a TextInputContextMenuLabelsHandle,
}

impl PopupPaintInputs<'_> {
    /// What the content paints with this frame, as the drawing helpers take
    /// it.
    pub(crate) fn surface(&self) -> PopupSurface {
        PopupSurface {
            chrome: self.chrome,
            appearance: self.appearance,
            material: self.material,
        }
    }
}

/// Read-only data for describing a popup to assistive technology: what
/// painting would show that the content does not keep itself.
pub(crate) struct PopupAccessibilityInputs<'a> {
    // Only the custom text context menu reads the labels.
    #[cfg_attr(
        native_text,
        allow(dead_code, reason = "native text editing has no custom context menu")
    )]
    pub(crate) text_input_menu_labels: &'a TextInputContextMenuLabelsHandle,
}

/// One input delivered to popup content.
///
/// A key the runner forwards keeps the popup's window and the modifiers it
/// tracked: widget panels translate the platform context-menu shortcut and
/// their first Tab with them, and the color picker needs a Shift that was
/// already held when it opened. Other content treats such a key as ordinary
/// keyboard input (see `into_event`).
pub(crate) enum Input<'a> {
    /// Widget input, as the popup window received it.
    Widget(Event<'a>),
    /// A key the runner forwards to the popup.
    NativeKey {
        key: &'a KeyEvent,
        window: &'a Window,
        modifiers: ModifiersState,
    },
}

impl<'a> Input<'a> {
    /// This input as a widget event, with a forwarded key as ordinary
    /// keyboard input.
    pub(crate) fn into_event(self) -> Event<'a> {
        match self {
            Self::Widget(event) => event,
            Self::NativeKey { key, .. } => Event::KeyboardInput(key),
        }
    }
}

/// Explicitly leave an editable suggestion list and return the current key to
/// its owner. An optional selection is delivered before normal editing resumes.
#[derive(Clone)]
pub(crate) struct KeyboardReturn {
    pub result: Option<crate::PopupValue>,
}

/// Local content behavior, independent of native window and hierarchy policy.
///
/// Unhandled optional input has no effect. In particular, the default focus
/// callback does not dismiss anything: the owner retains its explicit policy for
/// simple popups, while menus report their own local hierarchy intent. IME is
/// disabled unless the content exposes an editor and its cursor geometry.
pub(crate) trait PopupContent {
    /// Measure widget content before creating its native surface. Fixed-geometry
    /// popups already know their extent at construction.
    fn prepare(&mut self, _fonts: &FontContext) -> GuiResult<()> {
        Ok(())
    }

    /// Requested logical extent, preserving each content's minimum-size rules.
    fn logical_size(&self) -> LogicalSize<f64>;

    /// The native surface is ready. Children may use its identity and scale
    /// for nested popup requests. The runner retains ownership of the window.
    fn on_window_opened(&mut self, _window: &crate::Window) {}

    /// A nested control completed. Route its result by source even when the
    /// child took native focus from this popup.
    fn handle_result(&mut self, _result: &crate::PopupResult) -> PopupUpdate {
        PopupUpdate::none()
    }

    /// Handle `input`. Content returns no update for input it does not
    /// consume. Until content implements this itself, it receives the input
    /// through `handle_event` and `keyboard_event`.
    fn input(&mut self, input: Input<'_>) -> PopupUpdate {
        match input {
            Input::Widget(event) => self.handle_event(event),
            Input::NativeKey {
                key,
                window,
                modifiers,
            } => self.keyboard_event(key, window, modifiers),
        }
    }

    /// Widget panels translate the platform context-menu shortcut using their
    /// native owner. Built-in menus and pickers interpret the raw key themselves.
    fn keyboard_event(
        &mut self,
        key: &KeyEvent,
        _window: &Window,
        _modifiers: ModifiersState,
    ) -> PopupUpdate {
        self.handle_event(Event::KeyboardInput(key))
    }

    /// Dispatch widget input with a borrowed owner for nested popup requests.
    /// Built-in lightweight popups consume only their relevant input below.
    fn handle_event(&mut self, event: Event<'_>) -> PopupUpdate {
        match event {
            Event::TextDrop(drop) => self.text_drop(drop),
            Event::TextMoved(origin) => self.finish_text_move(origin),
            Event::PopupResult(result) => self.handle_result(result),
            Event::WindowFocused(active) => self.handle_focused(active),
            Event::CursorMoved { position, window } => self.handle_cursor_moved(position, window),
            Event::CursorLeft => self.handle_cursor_left(),
            Event::MouseInput {
                state,
                button,
                click_settings,
                position,
                window,
            } => self.handle_mouse_input(
                state,
                button,
                position,
                click_settings,
                window.text_drag_source(),
            ),
            Event::MouseWheel {
                delta,
                phase,
                source,
            } => self.handle_mouse_wheel(delta, phase, source),
            Event::ModifiersChanged(modifiers) => self.handle_modifiers_changed(modifiers),
            Event::KeyboardInput(key) => self.handle_keyboard_input(key),
            Event::Edit {
                command,
                repeat,
                kill_buffer,
                ..
            } => self.handle_edit_command(command, repeat, kill_buffer),
            Event::Ime(ime) => self.handle_ime(ime),
            Event::NativeText(edit) => self.native_text(edit),
            Event::Frame { now, window, .. } => self.handle_frame(now, window),
            Event::PresentNativeText(frame) => {
                self.present_native_text(frame);
                PopupUpdate::none()
            }
            _ => PopupUpdate::none(),
        }
    }

    /// Editable popups use the same controller as text fields in window content.
    fn text_drop(&mut self, _drop: crate::TextDrop<'_>) -> PopupUpdate {
        PopupUpdate::none()
    }

    fn finish_text_move(&mut self, _origin: &std::rc::Rc<crate::TextDragOrigin>) -> PopupUpdate {
        PopupUpdate::none()
    }

    /// One-shot local work, independent of painting and caret animation. Idle
    /// content returns None; handling a due update must consume or advance it.
    fn next_update_at(&self) -> Option<Instant> {
        None
    }

    fn handle_frame(&mut self, _now: Instant, _window: &Window) -> PopupUpdate {
        PopupUpdate::none()
    }

    /// Whether the content animates (for example a wheel glide) and needs a
    /// frame for every display refresh until it settles. The runner paces
    /// these frames like a window's; idle content returns false, so an idle
    /// popup requests no frames.
    fn animating(&self) -> bool {
        false
    }

    /// Advance animation to the frame at `now`, just before that frame
    /// paints. Only called while `animating` reports true.
    fn advance_frame(&mut self, _now: Instant) {}

    /// Native widget trees may need to mount a scroll view or open a child
    /// from a frame. Borrow the same window and scroll host as pointer input.
    fn animation_frame(
        &mut self,
        now: Instant,
        _window: &crate::Window,
        _scroll: crate::ScrollFrame<'_>,
    ) -> PopupUpdate {
        self.advance_frame(now);
        PopupUpdate::none()
    }

    fn handle_focused(&mut self, _focused: bool) -> PopupUpdate {
        PopupUpdate::none()
    }

    fn handle_cursor_moved(&mut self, _position: Point, _window: &crate::Window) -> PopupUpdate {
        PopupUpdate::none()
    }

    /// Describe the content to assistive technology: push its nodes, in
    /// popup-local logical coordinates, to `builder` and return the ones
    /// directly under the popup's document. Each node's path is what
    /// `handle_accessibility_action` receives for it. Content with nothing to
    /// describe, such as a decorative one, adds nothing.
    fn accessibility(
        &self,
        _builder: &mut AccessibilityBuilder,
        _inputs: PopupAccessibilityInputs<'_>,
    ) -> Vec<NodeId> {
        Vec::new()
    }

    /// Perform `request` on the node published with `path`, as the matching
    /// pointer or keyboard input would.
    fn handle_accessibility_action(
        &mut self,
        _path: &[usize],
        _request: &ActionRequest,
    ) -> PopupUpdate {
        PopupUpdate::none()
    }

    fn handle_cursor_left(&mut self) -> PopupUpdate {
        PopupUpdate::none()
    }

    fn handle_mouse_input(
        &mut self,
        _state: ElementState,
        _button: MouseButton,
        _position: Option<Point>,
        _click_settings: ClickSettings,
        _source: Option<&dyn crate::TextDragSource>,
    ) -> PopupUpdate {
        PopupUpdate::none()
    }

    fn handle_mouse_wheel(
        &mut self,
        _delta: &MouseScrollDelta,
        _phase: TouchPhase,
        _source: ScrollSource,
    ) -> PopupUpdate {
        PopupUpdate::none()
    }

    fn handle_modifiers_changed(&mut self, _modifiers: ModifiersState) -> PopupUpdate {
        PopupUpdate::none()
    }

    fn handle_keyboard_input(&mut self, _event: &KeyEvent) -> PopupUpdate {
        PopupUpdate::none()
    }

    /// Menus consume their own keys, even if unhandled. Editable suggestion
    /// lists explicitly hand typing back; the runner must close first, preserve
    /// native interpretation, and dispatch once to the originating owner.
    fn return_key_to_owner(&self, _event: &KeyEvent) -> Option<KeyboardReturn> {
        None
    }

    /// Owner-focused lists classify native editing intentions before the runner
    /// claims their raw companion key. The queue itself stays with its window.
    fn return_edit_to_owner(&self, _command: EditCommand, _repeat: bool) -> Option<KeyboardReturn> {
        None
    }

    /// Interpreted editing stays with this popup, even if it has no editor. An
    /// unhandled command must never fall through to a field in its owner window.
    fn handle_edit_command(
        &mut self,
        _command: EditCommand,
        _repeat: bool,
        _kill_buffer: &KillBuffer,
    ) -> PopupUpdate {
        PopupUpdate::none()
    }

    fn handle_ime(&mut self, _event: Ime) -> PopupUpdate {
        PopupUpdate::none()
    }

    fn render(
        &mut self,
        canvas: &Canvas,
        fonts: &FontContext,
        width: f32,
        height: f32,
        caret_visible: bool,
        paint: PopupPaintInputs<'_>,
    ) -> GuiResult<()>;

    /// The cursor over the content; the default is the OS arrow, for content
    /// with nothing to point at.
    fn cursor_icon(&self) -> CursorIcon {
        CursorIcon::Default
    }

    fn ime_allowed(&self) -> bool {
        false
    }

    /// Non-editing popups do not expose an editor behind their hierarchy.
    fn editing(&self) -> Option<EditingContext> {
        None
    }

    fn ime_cursor_area(&self) -> Option<ImeCursorArea> {
        None
    }

    /// The opaque panel fill this content's colors were chosen against, while
    /// the application's appearance is `appearance`. A native material behind
    /// the content takes this panel's theme (see `material`), so content
    /// painted from a captured style keeps glass that suits its own colors.
    fn panel_fill(&self, appearance: Appearance) -> Color;

    /// Collect the visible native text bodies of the frame that just painted,
    /// exactly like a window's widget tree does. Content without text fields
    /// publishes nothing, so its popup never mounts a native editor.
    fn present_native_text(&self, _frame: &NativeTextFrame) {}

    /// Apply a value committed by the popup's native text editor. The edit's
    /// focus token identifies its field; content ignores edits for any other.
    fn native_text(&mut self, _edit: &NativeTextEdit) -> PopupUpdate {
        PopupUpdate::none()
    }
}
