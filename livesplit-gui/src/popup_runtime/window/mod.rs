//! Popup identity, content dispatch and the existing window/focus policy.
//!
//! The application runner owns native windows, resolves deferred focus changes and
//! closes hierarchies. This module preserves per-kind suppression and input routing.
//! Nested content retains a non-owning producer for its originating command queue.
//! Callers must keep native handles valid when creating a popup. Parent lifetime on
//! teardown is retained by the runner through descendant resource release; native
//! destruction and protocol-role ordering remain backend responsibilities.
//!
//! Platform backends construct attributes and classify native initial focus. Content
//! supplies lazy inputs through the lower facade; this runtime owns state transitions.

use crate::{
    AccessibilityBuilder, AccessibilityTreeState, EditingContext, FontContext, GuiResult,
    ImeCursorArea, Window, WindowId, WindowTheme,
    accesskit::ActionRequest,
    graphics::{Canvas, Point, Rect},
    input::{
        CursorIcon, ElementState, Ime, KeyEvent, ModifiersState, MouseScrollDelta, ScrollSource,
        TouchPhase,
    },
    platform::{
        popup::{
            PopupHandle, PopupRole, apply_popup_window_appearance, apply_popup_window_theme,
            clears_owner_blur_suppression, hide_popup_window, popup_window_handle,
            show_popup_window,
        },
        windowing::{PopupAnchor, PopupSpec, SurfaceRequirements, WindowEvent},
    },
    popup_runtime::{
        PopupCommandProducer, PopupSourceId, PopupUpdate,
        content::{KeyboardReturn, PopupAccessibilityInputs, PopupContent, PopupPaintInputs},
        dropdown::DropdownPopup,
        focus::{OwnerInput, PopupFocus, PopupFocusPolicy},
        material,
        menu::MenuPopup,
        text_input_context_menu::TextInputContextMenuPopup,
        tooltip::TooltipPopup,
    },
    text_input::{
        EditCommand, KillBuffer,
        native::{Edit as NativeTextEdit, Frame as NativeTextFrame},
    },
    theme::{Appearance, AppearanceHandle},
    widgets::{DropdownPopupRequest, Event, PopupMenuPopupRequest, TooltipPopupRequest},
};
use dpi::{LogicalPosition, PhysicalPosition};
use raw_window_handle::{HandleError, HasWindowHandle, RawWindowHandle};
use std::time::Instant;

#[cfg(test)]
mod tests;

#[cfg(test)]
mod appearance_tests;

pub(crate) struct PopupWindow {
    source_id: PopupSourceId,
    owner_window_id: WindowId,
    kind: PopupKind,
    // This popup's own native window, once it has opened.
    native_handle: Option<PopupHandle>,
    // The native window that owns this popup, resolved by the popup manager
    // from the window it opened from (see `owner_for_children`). Content never
    // captures or stores native ownership itself.
    native_owner: Option<PopupHandle>,
    // The theme last given to the native window, once it has opened. A native
    // material behind the content must suit the colors painted on it.
    window_theme: Option<WindowTheme>,
    // Whether the backend installed a native material behind the window when
    // it opened; content leaves its panel to it while the presenter shows it.
    material: bool,
    // Local policy reports intent to the hierarchy owner, which resolves deferred
    // closure with live interaction checks. Parent-menu hover, submenu handoff and
    // OS focus loss cannot be decided from this content's focus event alone.
    focus: PopupFocus,
}

impl PopupWindow {
    pub(crate) fn dropdown(
        source_id: PopupSourceId,
        owner_window_id: WindowId,
        request: DropdownPopupRequest,
        fonts: Option<FontContext>,
        appearance: AppearanceHandle,
    ) -> Self {
        Self {
            source_id,
            owner_window_id,
            kind: PopupKind::Dropdown(DropdownPopup::new(request, fonts, appearance)),
            native_handle: None,
            native_owner: None,
            window_theme: None,
            material: false,
            focus: PopupFocus::active(PopupFocusPolicy::ContentManaged),
        }
    }

    pub(crate) fn suggestions(
        source_id: PopupSourceId,
        owner_window_id: WindowId,
        request: DropdownPopupRequest,
        fonts: Option<FontContext>,
        appearance: AppearanceHandle,
    ) -> Self {
        Self {
            source_id,
            owner_window_id,
            kind: PopupKind::Dropdown(DropdownPopup::suggestions(request, fonts, appearance)),
            native_handle: None,
            native_owner: None,
            window_theme: None,
            material: false,
            focus: PopupFocus::OwnerKeyboard,
        }
    }

    pub(crate) fn tooltip(
        source_id: PopupSourceId,
        owner_window_id: WindowId,
        request: TooltipPopupRequest,
    ) -> Self {
        Self {
            source_id,
            owner_window_id,
            kind: PopupKind::Tooltip(TooltipPopup::new(request)),
            native_handle: None,
            native_owner: None,
            window_theme: None,
            material: false,
            focus: PopupFocus::Passive,
        }
    }

    /// Custom editors are focusable anchored surfaces. Their content controls
    /// local interaction while the runner owns dismissal and nested windows.
    pub(crate) fn custom(
        source_id: PopupSourceId,
        owner_window_id: WindowId,
        anchor: Rect,
        screen_position: PhysicalPosition<i32>,
        border_radius: f32,
        content: impl PopupContent + 'static,
    ) -> Self {
        Self {
            source_id,
            owner_window_id,
            kind: PopupKind::Custom {
                content: Box::new(content),
                anchor,
                screen_position,
                border_radius,
            },
            native_handle: None,
            native_owner: None,
            window_theme: None,
            material: false,
            focus: PopupFocus::active(PopupFocusPolicy::CloseOnBlur),
        }
    }

    /// A text field's custom context menu. Only the portable editing engine
    /// opens one (see `text_input_context_menu`).
    #[cfg_attr(
        native_text,
        allow(dead_code, reason = "native text editing has no custom context menu")
    )]
    pub(crate) fn text_input_context_menu(
        source_id: PopupSourceId,
        owner_window_id: WindowId,
        popup: TextInputContextMenuPopup,
    ) -> Self {
        Self {
            source_id,
            owner_window_id,
            kind: PopupKind::TextInputContextMenu(popup),
            native_handle: None,
            native_owner: None,
            window_theme: None,
            material: false,
            focus: PopupFocus::active(PopupFocusPolicy::CloseOnBlur),
        }
    }

    pub(crate) fn menu(
        source_id: PopupSourceId,
        owner_window_id: WindowId,
        request: PopupMenuPopupRequest,
        fonts: Option<FontContext>,
        appearance: AppearanceHandle,
        producer: PopupCommandProducer,
    ) -> Self {
        let focus = PopupFocus::active(if request.is_submenu {
            PopupFocusPolicy::Submenu
        } else {
            PopupFocusPolicy::ContentManaged
        });
        Self {
            source_id,
            owner_window_id,
            kind: PopupKind::Menu(MenuPopup::new(request, fonts, appearance, producer)),
            native_handle: None,
            native_owner: None,
            window_theme: None,
            material: false,
            focus,
        }
    }

    pub(crate) fn owner_window_id(&self) -> WindowId {
        self.owner_window_id
    }

    pub(crate) fn source_id(&self) -> &PopupSourceId {
        &self.source_id
    }

    pub(crate) fn handle_result(&mut self, result: &crate::PopupResult) -> PopupUpdate {
        self.event(Event::PopupResult(result))
    }

    pub(crate) fn source_matches(&self, source_id: &PopupSourceId) -> bool {
        self.source_id.matches(source_id)
    }

    pub(crate) fn prepare(&mut self, fonts: &FontContext) -> GuiResult<()> {
        self.kind.content_mut().prepare(fonts)
    }

    /// An editor hosts independent interactions such as a dropdown or a whole
    /// menu chain. Completing one must return to the editor that opened it.
    pub(crate) fn hosts_controls(&self) -> bool {
        matches!(self.kind, PopupKind::Custom { .. })
    }

    /// What the windowing backend needs to create this popup's window, with
    /// presentation's creation-time `surface` requirements.
    pub(crate) fn spec(&self, surface: SurfaceRequirements) -> PopupSpec {
        PopupSpec {
            role: self.kind.native_role(),
            wants_focus: self.focus.wants_focus(),
            logical_size: self.kind.content().logical_size(),
            logical_position: point_to_logical_position(self.kind.logical_position()),
            anchor: self.kind.anchor(),
            screen_position: self.kind.screen_position(),
            native_owner: self.native_owner,
            surface,
        }
    }

    /// Record the native owner the popup manager resolved before creating
    /// this popup's window.
    pub(crate) fn set_native_owner(&mut self, owner: Option<PopupHandle>) {
        self.native_owner = owner;
    }

    /// The native owner for popups opened from this one. A menu passes its own
    /// owner on, so a whole menu hierarchy (submenus and their tooltips) stays
    /// owned by the window the root menu opened from. Other popups own what
    /// they open themselves, such as a color picker's text menu.
    pub(crate) fn owner_for_children(&self) -> Option<PopupHandle> {
        match self.kind {
            PopupKind::Menu(_) => self.native_owner,
            _ => self.native_handle,
        }
    }

    /// Apply only the initial-focus decision from the already-observed native
    /// handle. Failure and other platforms must preserve consumed suppression;
    /// assigning the constructor default here would swallow a later real blur.
    fn apply_opened_focus_policy(&mut self, handle: Result<RawWindowHandle, HandleError>) {
        self.focus
            .observe_opened(clears_owner_blur_suppression(handle));
    }

    /// `appearance` is the application's current theme. A native material
    /// behind the content must match the theme the rows are painted for.
    pub(crate) fn on_window_opened(&mut self, window: &Window, appearance: Appearance) {
        self.apply_opened_focus_policy(
            window
                .native()
                .window_handle()
                .map(|handle| handle.as_raw()),
        );
        let theme = material::theme_of(self.kind.content().panel_fill(appearance));
        self.window_theme = Some(theme);
        self.material =
            apply_popup_window_appearance(window.native(), self.kind.border_radius(), theme);
        self.native_handle = popup_window_handle(window.native());
        self.kind.on_window_opened(window);
    }

    /// Keep the native window's theme on the one the next paint uses, given
    /// the application's `live` appearance. Called before every paint; it only
    /// reaches the backend when that theme changed.
    pub(crate) fn sync_window_theme(&mut self, window: &Window, live: Appearance) {
        if let Some(theme) = self.window_theme_change(live)
            && self.material
        {
            apply_popup_window_theme(window.native(), theme);
        }
    }

    /// Whether the backend installed a native material behind this popup's
    /// window when it opened. Whether it shows also depends on the presenter.
    pub(crate) fn has_material(&self) -> bool {
        self.material
    }

    /// The theme the native window must switch to before painting with `live`,
    /// if it differs from the one it has, recording it as the window's. It is
    /// the theme of the panel the content's colors were chosen against: menus
    /// follow the live appearance, while captured styles keep their own.
    fn window_theme_change(&mut self, live: Appearance) -> Option<WindowTheme> {
        let theme = material::theme_of(self.kind.content().panel_fill(live));
        (self.window_theme.replace(theme) != Some(theme)).then_some(theme)
    }

    pub(crate) fn show(&self, window: &Window) {
        show_popup_window(
            window.native(),
            self.native_handle,
            self.focus.wants_focus(),
        );
    }

    /// A child of this popup, opened from `source`, is now shown in
    /// `window`; menus learn where their submenu ended up.
    pub(crate) fn child_opened(&mut self, source: &PopupSourceId, window: &Window) {
        if let PopupKind::Menu(menu) = &mut self.kind {
            menu.child_opened(source, window);
        }
    }

    pub(crate) fn submenu_source(&self) -> Option<&PopupSourceId> {
        match &self.kind {
            PopupKind::Menu(menu) => menu.child_source_id.as_ref(),
            _ => None,
        }
    }

    pub(crate) fn refresh_menu_geometry(&mut self, window: &Window) {
        if let PopupKind::Menu(menu) = &mut self.kind {
            menu.refresh_geometry(window);
        }
    }

    /// A Wayland popup may have no monitor until mapping. Inherit the opener's
    /// usable area before sizing; descendants retain it when their native
    /// window cannot yet report one. Application windows are queried directly.
    pub(crate) fn inherit_menu_placement(&mut self, owner: &Window, parent: Option<&Self>) {
        if let PopupKind::Menu(menu) = &mut self.kind {
            if let Some(PopupKind::Menu(parent)) = parent.map(|popup| &popup.kind) {
                menu.inherit_placement(parent);
            }
            menu.refresh_geometry(owner);
        }
    }

    pub(crate) fn child_closed(&mut self, child: &Self) -> bool {
        let mut changed = false;
        if let PopupKind::Menu(menu) = &mut self.kind {
            // Match the source, not native focus: replacing a submenu can have
            // already recorded the new child by the time the old one closes.
            // Focus may also stay on the owner (Wayland) or briefly return to
            // it (Windows), neither of which tells us which child still exists.
            if menu
                .child_source_id
                .as_ref()
                .is_some_and(|id| child.source_matches(id))
            {
                menu.forget_child();
                changed = true;
            }

            if menu
                .tooltip_source_id
                .as_ref()
                .is_some_and(|id| child.source_matches(id))
            {
                menu.tooltip_source_id = None;
                menu.open_tooltip_target = None;
            }
        }

        changed
    }

    pub(crate) fn before_close(&self, window: &Window) {
        hide_popup_window(window.native(), self.native_handle);
    }

    pub(crate) fn handle_focused(&mut self, focused: bool) -> PopupUpdate {
        if self.retains_owner_focus() {
            return PopupUpdate::none();
        }

        let update = self.event(Event::WindowFocused(focused));
        self.focus.after_content_focus(focused, update)
    }

    pub(crate) fn next_update_at(&self) -> Option<Instant> {
        self.kind.content().next_update_at()
    }

    pub(crate) fn event(&mut self, event: Event<'_>) -> PopupUpdate {
        self.kind.content_mut().handle_event(event)
    }

    pub(crate) fn animating(&self) -> bool {
        self.kind.content().animating()
    }

    pub(crate) fn advance_frame(
        &mut self,
        now: Instant,
        window: &Window,
        scroll: crate::ScrollFrame<'_>,
    ) -> PopupUpdate {
        self.kind.content_mut().animation_frame(now, window, scroll)
    }

    /// The popup's accessibility tree at its logical `width` and `height`;
    /// see `PopupContent::accessibility`.
    pub(crate) fn accessibility_tree(
        &self,
        width: f32,
        height: f32,
        inputs: PopupAccessibilityInputs<'_>,
    ) -> AccessibilityTreeState {
        let mut builder = AccessibilityBuilder::new("", Rect::from_wh(width, height));
        let children = self.kind.content().accessibility(&mut builder, inputs);
        builder.finish(children)
    }

    pub(crate) fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> PopupUpdate {
        self.kind
            .content_mut()
            .handle_accessibility_action(path, request)
    }

    pub(crate) fn handle_cursor_left(&mut self) -> PopupUpdate {
        self.event(Event::CursorLeft)
    }

    pub(crate) fn handle_mouse_wheel(
        &mut self,
        delta: &MouseScrollDelta,
        phase: TouchPhase,
        source: ScrollSource,
    ) -> PopupUpdate {
        self.event(Event::MouseWheel {
            delta,
            phase,
            source,
        })
    }

    pub(crate) fn handle_modifiers_changed(&mut self, modifiers: ModifiersState) -> PopupUpdate {
        self.event(Event::ModifiersChanged(modifiers))
    }

    pub(crate) fn keyboard_event(
        &mut self,
        event: &KeyEvent,
        window: &Window,
        modifiers: ModifiersState,
    ) -> PopupUpdate {
        self.kind
            .content_mut()
            .keyboard_event(event, window, modifiers)
    }

    #[cfg(test)]
    pub(crate) fn handle_keyboard_input(&mut self, event: &KeyEvent) -> PopupUpdate {
        self.event(Event::KeyboardInput(event))
    }

    pub(crate) fn return_key_to_owner(&self, event: &KeyEvent) -> Option<KeyboardReturn> {
        self.kind.content().return_key_to_owner(event)
    }

    pub(crate) fn return_edit_to_owner(
        &self,
        command: EditCommand,
        repeat: bool,
    ) -> Option<KeyboardReturn> {
        self.kind.content().return_edit_to_owner(command, repeat)
    }

    pub(crate) fn handle_ime(&mut self, event: Ime) -> PopupUpdate {
        self.event(Event::Ime(event))
    }

    pub(crate) fn handle_edit_command(
        &mut self,
        command: EditCommand,
        repeat: bool,
        kill_buffer: &KillBuffer,
    ) -> PopupUpdate {
        self.event(Event::Edit {
            command,
            repeat,
            kill_buffer,
            viewport: None,
        })
    }

    /// The owner's native text editor began or continued a composition. The
    /// root input method's preedit events never arrive then, so this stands in
    /// for them in the dismissal policy.
    pub(crate) fn handle_owner_composition(&mut self) -> PopupUpdate {
        self.focus.handle_owner_input(OwnerInput::TextComposition)
    }

    /// Classify the owner's window event for the dismissal policy.
    pub(crate) fn handle_owner_event(&mut self, event: &WindowEvent) -> PopupUpdate {
        let input = match event {
            WindowEvent::Ime(Ime::Preedit(text, _) | Ime::Commit(text)) if !text.is_empty() => {
                OwnerInput::TextComposition
            }
            WindowEvent::Focused(false) => OwnerInput::FocusLost,
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                ..
            } => OwnerInput::MousePress,
            _ => return PopupUpdate::none(),
        };

        self.focus.handle_owner_input(input)
    }

    pub(crate) fn render(
        &mut self,
        canvas: &Canvas,
        fonts: &FontContext,
        width: f32,
        height: f32,
        caret_visible: bool,
        paint: PopupPaintInputs<'_>,
    ) -> GuiResult<()> {
        self.kind
            .content_mut()
            .render(canvas, fonts, width, height, caret_visible, paint)
    }

    pub(crate) fn cursor_icon(&self) -> CursorIcon {
        self.kind.content().cursor_icon()
    }

    pub(crate) fn wants_focus(&self) -> bool {
        self.focus.wants_focus()
    }

    pub(crate) fn accepts_owner_input(&self) -> bool {
        self.focus.accepts_owner_input()
    }

    pub(crate) fn retains_owner_focus(&self) -> bool {
        self.focus.retains_owner_focus()
    }

    pub(crate) fn ime_allowed(&self) -> bool {
        self.kind.content().ime_allowed()
    }

    pub(crate) fn ime_cursor_area(&self) -> Option<ImeCursorArea> {
        self.kind.content().ime_cursor_area()
    }

    pub(crate) fn editing(&self) -> Option<EditingContext> {
        self.kind.content().editing()
    }

    pub(crate) fn present_native_text(&mut self, frame: &NativeTextFrame) {
        let update = self.event(Event::PresentNativeText(frame));
        debug_assert!(update.result.is_none() && !update.should_close());
    }

    pub(crate) fn native_text(&mut self, edit: &NativeTextEdit) -> PopupUpdate {
        self.event(Event::NativeText(edit))
    }
}

// Concrete storage preserves inline content, the picker's existing allocation and
// destruction order. Content dispatch borrows the common interface only here;
// native lifecycle and dismissal classification remain explicit window policy.
enum PopupKind {
    Custom {
        content: Box<dyn PopupContent>,
        anchor: Rect,
        screen_position: PhysicalPosition<i32>,
        border_radius: f32,
    },
    Dropdown(DropdownPopup),
    Menu(MenuPopup),
    // Uninhabited with native text editing (see `text_input_context_menu`).
    #[cfg_attr(
        native_text,
        allow(dead_code, reason = "native text editing has no custom context menu")
    )]
    TextInputContextMenu(TextInputContextMenuPopup),
    Tooltip(TooltipPopup),
}

impl PopupKind {
    fn content(&self) -> &dyn PopupContent {
        match self {
            Self::Custom { content, .. } => content.as_ref(),
            Self::Dropdown(popup) => popup,
            Self::Menu(popup) => popup,
            Self::TextInputContextMenu(popup) => popup,
            Self::Tooltip(popup) => popup,
        }
    }

    fn content_mut(&mut self) -> &mut dyn PopupContent {
        match self {
            Self::Custom { content, .. } => content.as_mut(),
            Self::Dropdown(popup) => popup,
            Self::Menu(popup) => popup,
            Self::TextInputContextMenu(popup) => popup,
            Self::Tooltip(popup) => popup,
        }
    }

    // Translate concrete content only at the higher boundary. The backend owns
    // parent/protocol classification and may skip this input entirely.
    fn native_role(&self) -> PopupRole {
        match self {
            Self::Menu(_) | Self::TextInputContextMenu(_) => PopupRole::PopupMenu,
            Self::Dropdown(_) | Self::Custom { .. } => PopupRole::Combo,
            Self::Tooltip(_) => PopupRole::Tooltip,
        }
    }

    fn on_window_opened(&mut self, window: &Window) {
        match self {
            Self::Custom { content, .. } => content.on_window_opened(window),
            Self::Menu(popup) => popup.on_window_opened(window),
            Self::Dropdown(_) | Self::TextInputContextMenu(_) | Self::Tooltip(_) => {}
        }
    }

    fn screen_position(&self) -> PhysicalPosition<i32> {
        match self {
            Self::Custom {
                screen_position, ..
            } => *screen_position,
            Self::Dropdown(popup) => popup.request().screen_position,
            Self::Menu(popup) => popup.request.screen_position,
            Self::TextInputContextMenu(popup) => popup.screen_position(),
            Self::Tooltip(popup) => popup.request.screen_position,
        }
    }

    fn anchor(&self) -> PopupAnchor {
        match self {
            Self::Menu(popup) => popup.request.anchor,
            Self::Custom { anchor, .. } => PopupAnchor::Below {
                size: dpi::LogicalSize::new(f64::from(anchor.width()), f64::from(anchor.height())),
            },
            Self::Dropdown(_) | Self::TextInputContextMenu(_) | Self::Tooltip(_) => {
                PopupAnchor::Point
            }
        }
    }

    fn logical_position(&self) -> Point {
        match self {
            Self::Custom { anchor, .. } => Point::new(anchor.left, anchor.top),
            Self::Dropdown(popup) => popup.request().logical_position,
            Self::Menu(popup) => popup.request.logical_position,
            Self::TextInputContextMenu(popup) => popup.logical_position(),
            Self::Tooltip(popup) => popup.request.logical_position,
        }
    }

    fn border_radius(&self) -> f32 {
        match self {
            Self::Custom { border_radius, .. } => *border_radius,
            Self::Dropdown(popup) => popup.request().style.popup_border_radius,
            Self::Menu(_) => 14.0,
            Self::TextInputContextMenu(_) => 14.0,
            Self::Tooltip(popup) => popup.request.style.border_radius,
        }
    }
}

fn point_to_logical_position(position: Point) -> LogicalPosition<f64> {
    LogicalPosition::new(position.x as f64, position.y as f64)
}
