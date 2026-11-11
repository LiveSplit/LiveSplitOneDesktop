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
    ClickSettings, EditingContext, FontContext, GuiResult, ImeCursorArea, Window, WindowId,
    WindowTheme,
    graphics::{Canvas, Point},
    input::{
        CursorIcon, ElementState, Ime, KeyEvent, ModifiersState, MouseButton, MouseScrollDelta,
        ScrollSource, TouchPhase,
    },
    platform::popup::{
        PopupHandle, PopupRole, apply_platform_popup_attributes, apply_popup_window_appearance,
        apply_popup_window_theme, clears_owner_blur_suppression, hide_popup_window,
        popup_definition_attributes, show_popup_window,
    },
    popup_runtime::{
        PopupCommandProducer, PopupSourceId, PopupUpdate,
        color_picker::ColorPickerPopup,
        content::{KeyboardReturn, PopupContent, PopupPaintInputs},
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
    widgets::{
        ColorPickerPopupRequest, DropdownPopupRequest, PopupMenuPopupRequest, TooltipPopupRequest,
    },
};
use dpi::{LogicalPosition, PhysicalPosition};
use std::time::Instant;
use winit::{
    event::{self, ButtonSource, WindowEvent},
    raw_window_handle::{HandleError, HasWindowHandle, RawWindowHandle},
    window::WindowAttributes,
};

#[cfg(test)]
mod tests;

#[cfg(test)]
mod appearance_tests;

pub(crate) struct PopupWindow {
    source_id: PopupSourceId,
    owner_window_id: WindowId,
    kind: PopupKind,
    native_handle: Option<PopupHandle>,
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
            window_theme: None,
            material: false,
            focus: PopupFocus::Passive,
        }
    }

    pub(crate) fn color_picker(
        source_id: PopupSourceId,
        owner_window_id: WindowId,
        request: ColorPickerPopupRequest,
        producer: PopupCommandProducer,
    ) -> Self {
        Self {
            source_id,
            owner_window_id,
            kind: PopupKind::ColorPicker(Box::new(ColorPickerPopup::new(request, producer))),
            native_handle: None,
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

    /// Nested text menus deliver to the picker that owns the text controller.
    /// Other popup kinds have no editable child controls and ignore the result.
    pub(crate) fn handle_result(&mut self, result: &crate::PopupResult) -> PopupUpdate {
        match &mut self.kind {
            PopupKind::ColorPicker(picker) => picker.handle_result(result),
            _ => PopupUpdate::none(),
        }
    }

    pub(crate) fn source_matches(&self, source_id: &PopupSourceId) -> bool {
        self.source_id.matches(source_id)
    }

    pub(crate) fn definition(
        &self,
        parent_window_handle: Option<RawWindowHandle>,
    ) -> WindowAttributes {
        let attributes = self.definition_attributes(parent_window_handle);
        apply_platform_popup_attributes(attributes, self.kind.native_owner(), parent_window_handle)
    }

    /// Calculate placement before attaching a native parent. Keeping that boundary
    /// explicit lets tests inspect handle variants without ever
    /// passing their synthetic tokens to native attachment or window creation.
    fn definition_attributes(
        &self,
        parent_window_handle: Option<RawWindowHandle>,
    ) -> WindowAttributes {
        popup_definition_attributes(
            parent_window_handle,
            || self.focus.wants_focus(),
            || self.kind.content().logical_size(),
            || point_to_logical_position(self.kind.logical_position()),
            || self.kind.screen_position(),
            || self.kind.native_role(),
        )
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
        self.material = apply_popup_window_appearance(
            window.native().as_ref(),
            self.kind.border_radius(),
            theme,
        );
        self.native_handle = window.popup_window_handle();
        self.kind.on_window_opened(window, self.native_handle);
    }

    /// Keep the native window's theme on the one the next paint uses, given
    /// the application's `live` appearance. Called before every paint; it only
    /// reaches the backend when that theme changed.
    pub(crate) fn sync_window_theme(&mut self, window: &Window, live: Appearance) {
        if let Some(theme) = self.window_theme_change(live)
            && self.material
        {
            apply_popup_window_theme(window.native().as_ref(), theme);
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
            window.native().as_ref(),
            self.native_handle,
            self.focus.wants_focus(),
        );
    }

    pub(crate) fn child_closed(&mut self, child: &Self) {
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
                menu.child_source_id = None;
                menu.open_submenu_index = None;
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
    }

    pub(crate) fn before_close(&self, window: &Window) {
        hide_popup_window(window.native().as_ref(), self.native_handle);
    }

    pub(crate) fn handle_focused(&mut self, focused: bool) -> PopupUpdate {
        if self.retains_owner_focus() {
            return PopupUpdate::none();
        }

        let update = self.kind.content_mut().handle_focused(focused);
        self.focus.after_content_focus(focused, update)
    }

    pub(crate) fn next_update_at(&self) -> Option<Instant> {
        self.kind.content().next_update_at()
    }

    pub(crate) fn handle_update(&mut self, now: Instant) -> PopupUpdate {
        self.kind.content_mut().handle_update(now)
    }

    pub(crate) fn animating(&self) -> bool {
        self.kind.content().animating()
    }

    pub(crate) fn advance_frame(&mut self, now: Instant) {
        self.kind.content_mut().advance_frame(now);
    }

    pub(crate) fn handle_cursor_moved(&mut self, position: Point) -> PopupUpdate {
        self.kind.content_mut().handle_cursor_moved(position)
    }

    pub(crate) fn handle_cursor_left(&mut self) -> PopupUpdate {
        self.kind.content_mut().handle_cursor_left()
    }

    pub(crate) fn handle_mouse_input(
        &mut self,
        state: ElementState,
        button: MouseButton,
        click_settings: ClickSettings,
    ) -> PopupUpdate {
        self.kind
            .content_mut()
            .handle_mouse_input(state, button, click_settings)
    }

    pub(crate) fn handle_mouse_wheel(
        &mut self,
        delta: &MouseScrollDelta,
        phase: TouchPhase,
        source: ScrollSource,
    ) -> PopupUpdate {
        self.kind
            .content_mut()
            .handle_mouse_wheel(delta, phase, source)
    }

    pub(crate) fn handle_modifiers_changed(&mut self, modifiers: ModifiersState) -> PopupUpdate {
        self.kind.content_mut().handle_modifiers_changed(modifiers)
    }

    pub(crate) fn handle_keyboard_input(&mut self, event: &KeyEvent) -> PopupUpdate {
        self.kind.content_mut().handle_keyboard_input(event)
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
        self.kind.content_mut().handle_ime(event)
    }

    pub(crate) fn handle_edit_command(
        &mut self,
        command: EditCommand,
        repeat: bool,
        kill_buffer: &KillBuffer,
    ) -> PopupUpdate {
        self.kind
            .content_mut()
            .handle_edit_command(command, repeat, kill_buffer)
    }

    /// The owner's native text editor began or continued a composition. The
    /// root input method's preedit events never arrive then, so this stands in
    /// for them in the dismissal policy.
    pub(crate) fn handle_owner_composition(&mut self) -> PopupUpdate {
        self.focus.handle_owner_input(OwnerInput::TextComposition)
    }

    /// Classify the owner's native window event for the dismissal policy.
    /// This still reads winit's own event because the runner hands over the
    /// owner's events before translating them.
    pub(crate) fn handle_owner_event(&mut self, event: &WindowEvent) -> PopupUpdate {
        let input = match event {
            WindowEvent::Ime(event::Ime::Preedit(text, _) | event::Ime::Commit(text))
                if !text.is_empty() =>
            {
                OwnerInput::TextComposition
            }
            WindowEvent::Focused(false) => OwnerInput::FocusLost,
            WindowEvent::PointerButton {
                state: event::ElementState::Pressed,
                button: ButtonSource::Mouse(_),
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

    pub(crate) fn present_native_text(&self, frame: &NativeTextFrame) {
        self.kind.content().present_native_text(frame);
    }

    pub(crate) fn native_text(&mut self, edit: &NativeTextEdit) -> PopupUpdate {
        self.kind.content_mut().native_text(edit)
    }
}

// Concrete storage preserves inline content, the picker's existing allocation and
// destruction order. Content dispatch borrows the common interface only here;
// native lifecycle and dismissal classification remain explicit window policy.
enum PopupKind {
    ColorPicker(Box<ColorPickerPopup>),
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
            Self::ColorPicker(popup) => popup.as_ref(),
            Self::Dropdown(popup) => popup,
            Self::Menu(popup) => popup,
            Self::TextInputContextMenu(popup) => popup,
            Self::Tooltip(popup) => popup,
        }
    }

    fn content_mut(&mut self) -> &mut dyn PopupContent {
        match self {
            Self::ColorPicker(popup) => popup.as_mut(),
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
            Self::Dropdown(_) | Self::ColorPicker(_) => PopupRole::Combo,
            Self::Tooltip(_) => PopupRole::Tooltip,
        }
    }

    fn on_window_opened(&mut self, window: &Window, native_handle: Option<PopupHandle>) {
        match self {
            Self::ColorPicker(popup) => popup.on_window_opened(window, native_handle),
            Self::Menu(popup) => popup.on_window_opened(window),
            Self::Dropdown(_) | Self::TextInputContextMenu(_) | Self::Tooltip(_) => {}
        }
    }

    fn screen_position(&self) -> PhysicalPosition<i32> {
        match self {
            Self::ColorPicker(popup) => popup.screen_position(),
            Self::Dropdown(popup) => popup.request().screen_position,
            Self::Menu(popup) => popup.request.screen_position,
            Self::TextInputContextMenu(popup) => popup.screen_position(),
            Self::Tooltip(popup) => popup.request.screen_position,
        }
    }

    fn logical_position(&self) -> Point {
        match self {
            Self::ColorPicker(popup) => popup.logical_position(),
            Self::Dropdown(popup) => popup.request().logical_position,
            Self::Menu(popup) => popup.request.logical_position,
            Self::TextInputContextMenu(popup) => popup.logical_position(),
            Self::Tooltip(popup) => popup.request.logical_position,
        }
    }

    fn native_owner(&self) -> Option<PopupHandle> {
        // FIXME: `native_owner` is stored in every popup request type and then
        // fanned back in here. That duplicates platform ownership plumbing with
        // regular window/dialog creation. Popups should receive an owner handle
        // from the popup manager once, while popup content stays platform-agnostic.
        // The opaque token confines native interpretation to the backend, but
        // content still stores ownership metadata instead of the popup manager.
        match self {
            Self::ColorPicker(popup) => popup.native_owner(),
            Self::Dropdown(popup) => popup.request().native_owner,
            Self::Menu(popup) => popup.request.native_owner,
            Self::TextInputContextMenu(popup) => popup.native_owner(),
            Self::Tooltip(popup) => popup.request.native_owner,
        }
    }

    fn border_radius(&self) -> f32 {
        match self {
            Self::ColorPicker(popup) => popup.border_radius(),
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
