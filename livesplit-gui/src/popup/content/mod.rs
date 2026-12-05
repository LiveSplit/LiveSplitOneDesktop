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
    AccessibilityBuilder, EditingContext, FontContext, GuiResult, ImeCursorArea, Window,
    accesskit::{ActionRequest, NodeId},
    appearance::theme::Appearance,
    graphics::{Canvas, Color},
    interaction::events::{CursorIcon, KeyEvent, ModifiersState},
    popup::{PopupUpdate, drawing::material::PopupSurface},
    text::editor::{EditCommand, TextInputContextMenuLabelsHandle},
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
/// All input arrives through `input`, where unhandled input has no effect. IME
/// is disabled unless the content exposes an editor and its cursor geometry.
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

    /// Handle `input`, returning no update for input the content does not
    /// consume. Widget events borrow the popup's window for nested popup
    /// requests. Some events carry obligations:
    ///
    /// - `PopupResult`: a nested control completed. Route its result by
    ///   source, even when the child took native focus from this popup.
    /// - `WindowFocused(false)`: content may ask to close, as a dropdown
    ///   asks for its subtree and a menu for its whole hierarchy, but the
    ///   runner decides whether to honor that request; content never closes
    ///   its window itself.
    /// - `Edit`: interpreted editing stays with this popup, even if it has no
    ///   editor. An unhandled command must never fall through to a field in
    ///   its owner window.
    /// - `PresentNativeText`: publish the visible native text bodies of the
    ///   frame that just painted, exactly like a window's widget tree does.
    ///   Content without text fields publishes nothing, so its popup never
    ///   mounts a native editor.
    /// - `NativeText`: a value committed by the popup's native text editor.
    ///   The edit's focus token identifies its field; content ignores edits
    ///   for any other.
    /// - `TextDrop` and `TextMoved`: editable popups use the same controller
    ///   as text fields in window content.
    fn input(&mut self, input: Input<'_>) -> PopupUpdate;

    /// One-shot local work, independent of painting and caret animation. Idle
    /// content returns None; handling a due update must consume or advance it.
    fn next_update_at(&self) -> Option<Instant> {
        None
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
}
