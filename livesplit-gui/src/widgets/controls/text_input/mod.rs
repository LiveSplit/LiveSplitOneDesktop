//! Text-input widget API, UI-thread model storage and shared popup contracts.
//!
//! Owns the model handle, widget state, construction and focus-transition helpers.
//! Private child impls provide suggestions, the editing engine's input handling
//! (`editing`) and the complete Widget interface; chrome holds the
//! caller-supplied configuration contract. The text-input subsystem owns
//! editing/layout primitives and the runner owns native windows. Callers keep
//! Rc/RefCell state on the UI thread and avoid reentering a model while
//! with_field_mut holds its borrow. Preserve field/drop and callback order
//! across edit notifications and popup cleanup.

use crate::{
    TextClipboard,
    graphics::{Point, Rect},
    interaction::press::Click,
    text::editor::{
        CaptionStatus, TextInputController, TextInputField, TextInputLayout, body::NativeBody,
    },
    widgets::{
        OverlayProducer, PopupMenuActionMap, PopupMenuHandle, TooltipStyle, Widget,
        controls::text_input::chrome::trailing_button::{
            BUTTON_WIDTH, TrailingButton, TrailingButtonKind,
        },
        overlays::anchored::AnchoredPopup,
    },
};
use std::{
    cell::RefCell,
    rc::{Rc, Weak},
    slice,
    time::Instant,
};

mod chrome;
mod editing;
mod input;
mod native;
mod retained;
pub(crate) mod suggestion_request;
mod suggestions;
#[cfg(test)]
mod tests;
mod widget;

pub use crate::text::editor::SuggestionOrder;
pub use crate::widgets::controls::text_input::chrome::actions::TextInputActionLabels;
pub use chrome::{SuggestionPopup, TextInputChrome};
pub use retained::RetainedTextInput;

// The model does not own its mounted view. A weak link allows an explicit
// retained mount to reuse its controller during tree replacement, then releases
// its controller, menus and view state when the last mount disappears.
struct Model<T> {
    field: RefCell<TextInputField<T>>,
    view: RefCell<Weak<RefCell<TextInput<T>>>>,
}

pub struct TextInputHandle<T>(Rc<Model<T>>);

impl<T> Clone for TextInputHandle<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T> TextInputHandle<T> {
    pub fn new(data: T, text: String, multiline: bool) -> Self {
        Self(Rc::new(Model {
            field: RefCell::new(TextInputField::new(data, text, multiline)),
            view: RefCell::default(),
        }))
    }

    pub fn text(&self) -> String {
        self.0.field.borrow().input.text().to_owned()
    }

    pub fn with_field_mut<R>(&self, apply: impl FnOnce(&mut TextInputField<T>) -> R) -> R {
        apply(&mut self.0.field.borrow_mut())
    }

    /// Install a changed model value after event dispatch, discarding the old
    /// value's undo history. A focused retained field keeps its selection:
    /// keyboard traversal can select it just before another field's blur
    /// recalculates its contents. An unmounted or unfocused field starts with
    /// the caret at the end. Call outside a field or view borrow.
    pub fn refresh_retained_text(&self, text: &str) {
        let focused = self
            .0
            .view
            .borrow()
            .upgrade()
            .is_some_and(|view| view.borrow().controller.focused_field().is_some());
        self.with_field_mut(|field| field.input.refresh_text(text, focused));
    }
}

pub struct TextInput<T> {
    model: TextInputHandle<T>,
    controller: TextInputController,
    layouts: Vec<TextInputLayout>,
    native: NativeBody,
    rect: Rect,
    cursor_position: Point,
    // What only the selected editing engine needs (see `editing`). The native
    // engine keeps nothing here, so it never reads the slot.
    #[cfg_attr(
        native_text,
        allow(dead_code, reason = "the native engine keeps no widget state")
    )]
    editing: editing::State,
    suggestion_popup: AnchoredPopup,
    suggestion_menu: PopupMenuHandle,
    suggestion_actions: PopupMenuActionMap<String>,
    pending_suggestions: Option<Instant>,
    suggestion_click: Click,
    dismissed_inline_suggestion: Option<DismissedInlineSuggestion>,
    preserve_selection_on_next_blur: bool,
    // Native activation controls focus painting; logical field focus can survive
    // deactivation while an AppKit text-service panel delivers an insertion.
    window_active: bool,
    selection_active: bool,
    // Ordinary inputs do not need to carry two compiled icons and button state.
    trailing_button: Option<Box<TrailingButton>>,
    // Context/suggestion menus share this weak originating producer.
    popups: OverlayProducer,
    inline_actions: Option<Box<crate::widgets::controls::text_input::chrome::actions::State>>,
    // When the busy spinner first showed and the latest frame's time, which
    // together turn it. Both stay unset while no spinner is shown.
    spinner_started: Option<Instant>,
    frame_time: Option<Instant>,
    // Where the field was when it was last painted. While it differs from
    // `rect`, the field moved without being painted (containers skip fields
    // scrolled out of view), and `layouts` no longer shows where it is.
    painted_rect: Rect,
    #[cfg(win32_backend)]
    painted_revision: Option<u64>,
    // The visible window-space area the containers last published, so a
    // spinner scrolled out of view stops animating. None until published,
    // when the whole field counts as visible.
    viewport: Option<Rect>,
}

/// [`TextInput::pointer_layouts`] for callers that borrow the widget's other
/// fields at the same time: `layouts` while the field is where it was
/// painted (`painted_rect` equals `rect`), none otherwise.
pub(crate) fn pointer_geometry(
    layouts: &[TextInputLayout],
    painted_rect: Rect,
    rect: Rect,
) -> &[TextInputLayout] {
    if painted_rect == rect { layouts } else { &[] }
}

#[derive(Clone, PartialEq, Eq)]
struct DismissedInlineSuggestion {
    input_text: String,
    suggestion_value: String,
}

impl<T> TextInput<T>
where
    T: TextInputChrome,
{
    /// Reuse the mounted input when reconstructing its parent chrome.
    ///
    /// Build the replacement before dropping the old mount. Both must use the
    /// same model and popup producer, and only one mount may receive input or
    /// paint at a time. With no mounted view this has the same initialization
    /// behavior as `new`; the weak model cache cannot retain native resources.
    pub(crate) fn retained_with_overlays(
        model: TextInputHandle<T>,
        popups: &OverlayProducer,
    ) -> RetainedTextInput<T> {
        Self::retained_with(model, TextInputController::new, popups)
    }

    /// Mount a field that shares clipboard ownership with the rest of its
    /// application. Retained mounts must belong to the same editing session.
    pub(crate) fn retained_with_overlay_clipboard(
        model: TextInputHandle<T>,
        popups: &OverlayProducer,
        clipboard: &TextClipboard,
    ) -> RetainedTextInput<T> {
        Self::retained_with(
            model,
            || TextInputController::with_clipboard(clipboard.clone()),
            popups,
        )
    }

    fn retained_with(
        model: TextInputHandle<T>,
        controller: impl FnOnce() -> TextInputController,
        popups: &OverlayProducer,
    ) -> RetainedTextInput<T> {
        let existing = model.0.view.borrow().upgrade();
        let view = existing.unwrap_or_else(|| {
            let view = Rc::new(RefCell::new(Self::with_controller(
                model.clone(),
                popups,
                controller(),
            )));
            *model.0.view.borrow_mut() = Rc::downgrade(&view);
            view
        });
        RetainedTextInput::from_view(view)
    }

    /// Initialize editing state for this model and retain a weak popup producer.
    /// Controller/model callbacks keep their construction order; context menus and
    /// suggestions cannot select an unrelated runtime from ambient state.
    pub(crate) fn with_overlays(model: TextInputHandle<T>, popups: &OverlayProducer) -> Self {
        Self::with_controller(model, popups, TextInputController::new())
    }

    /// Create a field using the clipboard retained by its caller.
    pub(crate) fn with_overlay_clipboard(
        model: TextInputHandle<T>,
        popups: &OverlayProducer,
        clipboard: &TextClipboard,
    ) -> Self {
        Self::with_controller(
            model,
            popups,
            TextInputController::with_clipboard(clipboard.clone()),
        )
    }

    // Keep controller ownership explicit so windowless editing tests can omit
    // the native clipboard service. Production still creates its controller
    // before mounting field/view state, preserving resource initialization order.
    fn with_controller(
        model: TextInputHandle<T>,
        popups: &OverlayProducer,
        mut controller: TextInputController,
    ) -> Self {
        model.with_field_mut(|field| controller.set_focused_field(slice::from_mut(field), None));
        Self {
            model,
            controller,
            layouts: Vec::new(),
            native: NativeBody::bind(crate::text::editor::NATIVE_EDITING),
            rect: Rect::new_empty(),
            cursor_position: Point::new(0.0, 0.0),
            editing: editing::State::new(),
            suggestion_popup: AnchoredPopup::observed(popups),
            suggestion_menu: PopupMenuHandle::new(Vec::new()),
            suggestion_actions: PopupMenuActionMap::new(),
            pending_suggestions: None,
            suggestion_click: Click::default(),
            dismissed_inline_suggestion: None,
            preserve_selection_on_next_blur: false,
            window_active: true,
            selection_active: true,
            trailing_button: None,
            popups: popups.clone(),
            inline_actions: None,
            spinner_started: None,
            frame_time: None,
            viewport: None,
            painted_rect: Rect::new_empty(),
            #[cfg(win32_backend)]
            painted_revision: None,
        }
    }

    /// Supply localized names/help for numeric arrows and the suggestion opener.
    /// These remain subcontrols of the input rather than additional Tab stops.
    #[cfg(any(test, not(win32_backend)))]
    pub fn with_action_tooltips(
        mut self,
        labels: TextInputActionLabels,
        style: TooltipStyle,
    ) -> Self {
        self.set_action_tooltips(labels, style);
        self
    }

    /// Use the caller's shared UI-session kill buffer rather than a private one.
    /// Configure before dispatching input; sharing stores no field or view handle.
    /// Interpreted edits use the session buffer supplied by their event instead.
    /// A platform text editor keeps its own kill ring and ignores the buffer.
    #[cfg(not(win32_backend))]
    pub fn with_kill_buffer(mut self, buffer: crate::text::editor::KillBuffer) -> Self {
        self.share_kill_buffer(buffer);
        self
    }

    fn set_action_tooltips(&mut self, labels: TextInputActionLabels, style: TooltipStyle) {
        self.inline_actions = Some(Box::new(
            crate::widgets::controls::text_input::chrome::actions::State::new(
                Some(labels),
                style,
                &self.popups,
            ),
        ));
    }

    /// Enable help for the password eye using the chrome's live show/hide labels.
    /// The parent retains responsibility for the button's existing focus and name.
    #[cfg(any(test, not(win32_backend)))]
    pub fn with_secret_tooltip(mut self, style: TooltipStyle) -> Self {
        self.set_secret_tooltip(style);
        self
    }

    fn set_secret_tooltip(&mut self, style: TooltipStyle) {
        self.inline_actions = Some(Box::new(
            crate::widgets::controls::text_input::chrome::actions::State::new(
                None,
                style,
                &self.popups,
            ),
        ));
    }

    fn clear_focus_state(&mut self) -> bool {
        // Logical blur always ends both the insertion target and its transient
        // UI. Keep all cleanup independent: closing a visible menu must not
        // short-circuit the controller's blur or leave its editing lease live.
        self.suggestion_click.cancel();
        let popup_changed = self.close_suggestion_menu();
        let help_changed = self
            .inline_actions
            .as_mut()
            .is_some_and(|actions| actions.cancel());
        let button_changed = self.trailing_button.as_mut().is_some_and(|toggle| {
            toggle.pointer_pressed = false;
            toggle.button.clear_focus()
        });
        let preserve_selection = self.preserve_selection_on_next_blur;
        self.preserve_selection_on_next_blur = false;
        self.dismissed_inline_suggestion = None;
        self.model.with_field_mut(|field| {
            let blur_changed = if preserve_selection {
                self.controller.blur(slice::from_mut(field), false)
            } else {
                self.controller.blur(slice::from_mut(field), true)
            };

            let data_changed = field.data.on_blur(&mut field.input);
            blur_changed || data_changed || button_changed || popup_changed || help_changed
        })
    }

    /// The last paint's geometry for pointer input: none while the field has
    /// moved since it was painted, so pointer input cannot reach it at the
    /// place it was last painted (it may be scrolled out of view, where
    /// containers skip painting it). Keyboard editing and the input method
    /// keep using `layouts`: a moved field's text, caret and line geometry
    /// stay valid relative to each other, and a focused field scrolled out
    /// of view must still respond to Home, End and the arrow keys.
    pub(crate) fn pointer_layouts(&self) -> &[TextInputLayout] {
        pointer_geometry(&self.layouts, self.painted_rect, self.rect)
    }

    /// Accessibility and retry focus need bounds before the first paint. The
    /// caption corner is known at layout, while a captionless field uses a
    /// provisional trailing target until its value row has been shaped.
    fn status_rect(&self) -> Rect {
        self.pointer_layouts()
            .first()
            .and_then(|layout| layout.status_rect())
            .unwrap_or_else(|| {
                let field = self.model.0.field.borrow();
                if let Some(corner) = CaptionStatus::for_caption(
                    field.data.caption(),
                    &field.data.style(&field.input),
                    self.rect.width(),
                ) {
                    return corner.rect(self.rect);
                }
                Rect::new(
                    (self.rect.right - BUTTON_WIDTH).max(self.rect.left),
                    self.rect.top,
                    self.rect.right,
                    self.rect.bottom,
                )
            })
    }

    /// Perform what the trailing button's kind stands for.
    fn activate_trailing_button(&mut self) {
        match self.trailing_button.as_ref().map(|button| &button.kind) {
            Some(TrailingButtonKind::Visibility(_)) => self.toggle_secret_visibility(),
            Some(TrailingButtonKind::Retry) => {
                self.model
                    .with_field_mut(|field| field.data.retry_status(&mut field.input));
            }
            None => {}
        }
    }

    fn toggle_secret_visibility(&mut self) {
        self.model.with_field_mut(|field| {
            field
                .input
                .set_secret_visible(!field.input.is_secret_visible());
        });
    }

    fn focus_text_field(&mut self) -> bool {
        if let Some(toggle) = self.trailing_button.as_mut() {
            toggle.button.clear_focus();
        }

        let changed = self.controller.focused_field().is_none();
        if changed {
            self.model.with_field_mut(|field| {
                self.controller
                    .set_focused_field(slice::from_mut(field), Some(0));
            });
        }
        changed
    }

    fn focus_for_accessible_edit(&mut self) {
        if self.model.0.field.borrow().data.focus_on_accessible_edit() {
            self.focus_text_field();
        }
    }

    fn focus_trailing_button(&mut self) -> bool {
        let Some(toggle) = self.trailing_button.as_mut() else {
            return false;
        };
        // Moving within the field must retain its selection. The controller is
        // blurred only to stop keyboard/IME events editing while the button has
        // focus; the button never replaces or resets the input model.
        self.model.with_field_mut(|field| {
            self.controller.blur(slice::from_mut(field), false);
        });
        toggle.button.focus_first()
    }
}

#[cfg(win32_backend)]
impl<T: TextInputChrome> crate::text::editor::editing::retained::Model
    for Weak<RefCell<TextInput<T>>>
{
    fn token(&self) -> Option<crate::text::editor::editing::Token> {
        let view = self.upgrade()?;
        let view = view.try_borrow().ok()?;
        let field = view.model.0.field.try_borrow().ok()?;
        Some(view.controller.editing(slice::from_ref(&*field))?.target)
    }

    fn visit(
        &self,
        body: &mut dyn FnMut(
            &mut crate::text::editor::TextInput,
            crate::text::editor::editing::retained::Layout<'_>,
        ),
    ) -> Option<()> {
        let view = self.upgrade()?;
        let view = view.try_borrow().ok()?;
        let mut field = view.model.0.field.try_borrow_mut().ok()?;
        let layout = view
            .pointer_layouts()
            .first()
            .filter(|_| view.painted_revision == Some(field.input.revision()));
        body(&mut field.input, layout.map(|l| (l, view.viewport)));
        Some(())
    }
}
