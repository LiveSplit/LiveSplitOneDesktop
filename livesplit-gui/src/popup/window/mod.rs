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
    appearance::theme::{Appearance, AppearanceHandle},
    graphics::{Canvas, Rect},
    host::window::anchor::{PopupAnchor, PopupOpeningFocus, PopupPlacement, PopupRole, RectAnchor},
    interaction::events::{
        CursorIcon, Ime, KeyEvent, ModifiersState, MouseScrollDelta, ScrollSource, TouchPhase,
    },
    popup::{
        PopupCommandProducer, PopupUpdate,
        content::{
            Input, KeyboardReturn, PopupAccessibilityInputs, PopupContent, PopupPaintInputs,
            dropdown::DropdownPopup, menu::MenuPopup,
            text_input_context_menu::TextInputContextMenuPopup, tooltip::TooltipPopup,
        },
        drawing::material,
        focus::{OwnerInput, PopupFocus, PopupFocusPolicy},
    },
    text::editor::{
        EditCommand, KillBuffer,
        native::{Edit as NativeTextEdit, Frame as NativeTextFrame},
    },
    widgets::{
        DropdownPopupRequest, Event, PopupMenuPopupRequest, TooltipPopupRequest,
        overlays::source::PopupSourceId,
    },
};
use dpi::PhysicalPosition;
use std::time::Instant;

#[cfg(test)]
mod tests;

pub(crate) struct PopupWindow {
    source_id: PopupSourceId,
    owner_window_id: WindowId,
    kind: PopupKind,
    // The theme last given to the native window, once it has opened. A native
    // material behind the content must suit the colors painted on it.
    window_theme: Option<WindowTheme>,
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
            kind: PopupKind::Dropdown(Box::new(DropdownPopup::new(request, fonts, appearance))),
            window_theme: None,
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
            kind: PopupKind::Dropdown(Box::new(DropdownPopup::suggestions(
                request, fonts, appearance,
            ))),
            window_theme: None,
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
            window_theme: None,
            focus: PopupFocus::Passive,
        }
    }

    /// Custom editors are focusable anchored surfaces. Their content controls
    /// local interaction while the runner owns dismissal and nested windows.
    pub(crate) fn custom(
        source_id: PopupSourceId,
        owner_window_id: WindowId,
        anchor: RectAnchor,
        border_radius: f32,
        content: impl PopupContent + 'static,
    ) -> Self {
        Self {
            source_id,
            owner_window_id,
            kind: PopupKind::Custom {
                content: Box::new(content),
                anchor,
                border_radius,
            },
            window_theme: None,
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
            window_theme: None,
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
        wheel_glides: bool,
    ) -> Self {
        let focus = PopupFocus::active(if request.is_submenu() {
            PopupFocusPolicy::Submenu
        } else {
            PopupFocusPolicy::ContentManaged
        });
        Self {
            source_id,
            owner_window_id,
            kind: PopupKind::Menu(Box::new(MenuPopup::new(
                request,
                fonts,
                appearance,
                producer,
                wheel_glides,
            ))),
            window_theme: None,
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

    /// Describe the content in owner coordinates before native attachment. A
    /// backend can select its own placement protocol from these same values.
    pub(crate) fn placement(&self) -> PopupPlacement {
        let (anchor, screen_position) = self.kind.placement();
        PopupPlacement {
            role: self.kind.native_role(),
            wants_focus: self.focus.wants_focus(),
            logical_size: self.kind.content().logical_size(),
            anchor,
            screen_position,
        }
    }

    /// Menus keep a whole submenu hierarchy attached to its original owner.
    /// Other contents own their children through the window they opened in.
    pub(crate) fn owner_for_children<T>(&self, owner: Option<T>, own: Option<T>) -> Option<T> {
        match self.kind {
            PopupKind::Menu(_) => owner,
            _ => own,
        }
    }

    /// Record who owns dismissal before the first focus notification arrives.
    pub(crate) fn observe_opened_focus(&mut self, observation: PopupOpeningFocus) {
        self.focus.observe_opened(observation);
    }

    pub(crate) fn border_radius(&self) -> f32 {
        self.kind.border_radius()
    }

    pub(crate) fn content_opened(&mut self, window: &Window) {
        self.kind.on_window_opened(window);
    }

    /// Record the initial theme even when a backend installs no material.
    pub(crate) fn opening_theme(&mut self, appearance: Appearance) -> WindowTheme {
        let theme = material::theme_of(self.kind.content().panel_fill(appearance));
        self.window_theme = Some(theme);
        theme
    }

    /// The theme the native window must switch to before painting with `live`,
    /// if it differs from the one it has, recording it as the window's. It is
    /// the theme of the panel the content's colors were chosen against: menus
    /// follow the live appearance, while captured styles keep their own.
    pub(crate) fn window_theme_change(&mut self, live: Appearance) -> Option<WindowTheme> {
        let theme = material::theme_of(self.kind.content().panel_fill(live));
        (self.window_theme.replace(theme) != Some(theme)).then_some(theme)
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
    pub(crate) fn inherit_menu_placement(
        &mut self,
        owner: &Window,
        parent: Option<&Self>,
        appearance: Appearance,
    ) {
        if let PopupKind::TextInputContextMenu(menu) = &mut self.kind {
            // Text fields and color-picker channels enqueue the same popup.
            // Resolve its metrics once for the monitor that owns this opening.
            let available = owner
                .popup_area()
                .map(|(_, size)| size.to_logical::<f64>(owner.scale_factor()));
            menu.size_for_owner(appearance, available);
        }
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
        self.kind.content_mut().input(Input::Widget(event))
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
        self.kind.content_mut().input(Input::NativeKey {
            key: event,
            window,
            modifiers,
        })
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

    pub(crate) fn handle_owner_input(&mut self, input: OwnerInput) -> PopupUpdate {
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

// Concrete storage preserves the picker's existing allocation and
// destruction order. Dropdowns and menus hold far more state than the other
// kinds (row metrics, pointer aim, child and tooltip bookkeeping, a wheel
// glide), so each lives behind one allocation per opened popup instead of
// making every popup as large as the largest kind. Content dispatch borrows
// the common interface only here; native lifecycle and dismissal
// classification remain explicit window policy.
enum PopupKind {
    Custom {
        content: Box<dyn PopupContent>,
        anchor: RectAnchor,
        border_radius: f32,
    },
    Dropdown(Box<DropdownPopup>),
    Menu(Box<MenuPopup>),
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
            Self::Dropdown(popup) => popup.as_ref(),
            Self::Menu(popup) => popup.as_ref(),
            Self::TextInputContextMenu(popup) => popup,
            Self::Tooltip(popup) => popup,
        }
    }

    fn content_mut(&mut self) -> &mut dyn PopupContent {
        match self {
            Self::Custom { content, .. } => content.as_mut(),
            Self::Dropdown(popup) => popup.as_mut(),
            Self::Menu(popup) => popup.as_mut(),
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

    fn placement(&self) -> (PopupAnchor, PhysicalPosition<i32>) {
        match self {
            Self::Custom { anchor, .. } => {
                (PopupAnchor::Below(anchor.rect), anchor.screen_position)
            }
            Self::Tooltip(popup) => {
                let anchor = popup.request.anchor;
                (PopupAnchor::Below(anchor.rect), anchor.screen_position)
            }
            Self::Dropdown(popup) => {
                let anchor = popup.request().anchor;
                (PopupAnchor::BelowStart(anchor.rect), anchor.screen_position)
            }
            Self::Menu(popup) => (popup.request.anchor, popup.request.screen_position),
            Self::TextInputContextMenu(popup) => popup.placement(),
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
