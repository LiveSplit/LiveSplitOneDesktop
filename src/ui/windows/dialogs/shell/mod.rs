//! Shared dialog-window definition, presentation and activation routing.
//!
//! Content supplies its retained scaffold, title and typed responses; application
//! workflows own their effects and the runtime owns native windows. Callers keep
//! content on the UI thread, provide unique owner/key identities and choose focus
//! and activation policy explicitly. Keyboard/button activation is guarded where
//! requested, while accessibility actions retain their immediate response path.

use crate::ui::windows::{
    WindowContent, WindowWidget, main_window_icon, widget_accessibility_tree,
};
use livesplit_gui::{
    AccessibilityTreeState, DialogKeyAction, EditingContext, FontContext, FrameRequest, GuiResult,
    NativeSwitches, NativeTextBodies, WindowDefinition, WindowKey, WindowTheme,
    accesskit::ActionRequest,
    dialog_key_action,
    dpi::LogicalSize,
    graphics::Canvas,
    input::{CursorIcon, ElementState, Key, ModifiersState, NamedKey},
    text_input::EditCommand,
    theme::{Appearance, AppearanceHandle},
    widgets::{DialogScaffold, Event, LabelHit, RenderState, Update, Widget},
};
use std::{
    borrow::Cow,
    time::{Duration, Instant},
};

// Ignore the opening key/click for the established 150 ms interval. This prevents
// a reset/confirmation shortcut from immediately accepting its new dialog too.
const INITIAL_ACTIVATION_SUPPRESSION: Duration = Duration::from_millis(150);

#[cfg(test)]
mod tests;

/// Content-specific title and responses, independent of native window resources.
/// An absent default/cancel response leaves the event with the retained scaffold.
pub trait DialogContent {
    type Action: 'static;
    type Command;

    /// Compose the body and footer for the supplied palette. Reuse the
    /// content's editing handles so changing colors preserves pending input.
    fn build_root(&self, appearance: Appearance) -> DialogScaffold<Self::Action>;

    /// Refresh language-dependent document content before deciding whether the
    /// mounted tree needs rebuilding. Most dialogs have live action labels.
    fn refresh_content(&mut self) -> bool {
        false
    }

    fn title(&self) -> Cow<'_, str>;

    fn default_command(&self, key: WindowKey) -> Option<Self::Command>;

    fn cancel_command(&self, key: WindowKey) -> Option<Self::Command>;

    fn activate(&self, key: WindowKey, action: Self::Action) -> Update<Self::Command>;
}

#[derive(Clone, Copy)]
pub struct DialogGeometry {
    pub initial: LogicalSize<f64>,
    pub minimum: LogicalSize<f64>,
    /// Allow the user to adjust the viewport independently of its initial size.
    pub resizable: bool,
}

pub enum InitialFocus {
    First,
    Last,
}

pub enum ActivationPolicy {
    Guarded,
    Immediate,
}

pub struct DialogInteraction {
    pub focus: InitialFocus,
    pub activation: ActivationPolicy,
}

enum ActivationGate {
    Guarded { opened_at: Instant },
    Immediate,
}

impl ActivationGate {
    fn suppressed(&self, now: &mut impl FnMut() -> Instant) -> bool {
        match self {
            Self::Guarded { opened_at } => {
                now().duration_since(*opened_at) < INITIAL_ACTIVATION_SUPPRESSION
            }
            Self::Immediate => false,
        }
    }
}

/// Owns the retained body/footer and their shared window protocol. Content is
/// statically dispatched, so message-free events allocate no routing envelope.
pub struct DialogWindow<C: DialogContent> {
    key: WindowKey,
    owner: WindowKey,
    geometry: DialogGeometry,
    content: C,
    appearance: AppearanceHandle,
    painted_appearance: Appearance,
    root: DialogScaffold<C::Action>,
    // None means the first native focus has already been handled. Later focus
    // notifications must not restart traversal or steal the user's input focus.
    initial_focus: Option<InitialFocus>,
    activation: ActivationGate,
    modifiers: ModifiersState,
}

impl<C: DialogContent> DialogWindow<C> {
    pub fn with_content(
        key: WindowKey,
        owner: WindowKey,
        geometry: DialogGeometry,
        interaction: DialogInteraction,
        content: C,
        appearance: AppearanceHandle,
    ) -> Self {
        let painted_appearance = appearance.get();
        let root = content.build_root(painted_appearance);
        Self {
            key,
            owner,
            geometry,
            content,
            appearance,
            painted_appearance,
            root,
            initial_focus: Some(interaction.focus),
            activation: match interaction.activation {
                ActivationPolicy::Guarded => ActivationGate::Guarded {
                    opened_at: Instant::now(),
                },
                ActivationPolicy::Immediate => ActivationGate::Immediate,
            },
            modifiers: ModifiersState::empty(),
        }
    }

    pub fn content_mut(&mut self) -> &mut C {
        &mut self.content
    }

    #[cfg(test)]
    pub fn content(&self) -> &C {
        &self.content
    }

    fn handle_event_with_clock(
        &mut self,
        event: Event<'_>,
        now: impl FnMut() -> Instant,
    ) -> Update<C::Command> {
        self.handle_event_with_policy(event, now, dialog_key_action)
    }

    // Inject only key classification and time. This lets tests exercise native
    // default/cancel decisions against the actual retained footer without a
    // window, while production always selects the GUI backend's native policy.
    fn handle_event_with_policy(
        &mut self,
        event: Event<'_>,
        mut now: impl FnMut() -> Instant,
        key_action: impl Fn(Key<&str>, ModifiersState, bool) -> DialogKeyAction,
    ) -> Update<C::Command> {
        match &event {
            Event::ModifiersChanged(modifiers) => self.modifiers = *modifiers,
            Event::Focused(false) | Event::WindowFocused(false) => {
                self.modifiers = ModifiersState::empty()
            }
            _ => {}
        }

        if matches!(&event, Event::Focused(true) | Event::WindowFocused(true))
            && let Some(focus) = self.initial_focus.take()
        {
            let changed = match focus {
                InitialFocus::First => self.root.focus_first(),
                InitialFocus::Last => self.root.focus_last(),
            };

            return Update::redraw_if(changed);
        }

        match &event {
            Event::Edit {
                command: EditCommand::InsertNewline | EditCommand::Cancel,
                ..
            } => {
                if self.activation.suppressed(&mut now) {
                    return Update::none();
                }

                // Native selectors describe the interpreted intention, including
                // custom key bindings. Do not classify the original key again.
                let command = if matches!(
                    event,
                    Event::Edit {
                        command: EditCommand::Cancel,
                        ..
                    }
                ) {
                    self.content.cancel_command(self.key)
                } else {
                    self.content.default_command(self.key)
                };

                if let Some(command) = command {
                    return Update::redraw_with(command);
                }
            }
            Event::KeyboardInput(key_event) if key_event.state == ElementState::Pressed => {
                let action = key_action(
                    key_event.logical_key.as_ref(),
                    self.modifiers,
                    self.root.footer_has_focus(),
                );

                if action == DialogKeyAction::Ignore {
                    return Update::none();
                }

                // Winit reports Space as a character. Suppress it too so the
                // key that opened the dialog cannot immediately activate it.
                // Native character shortcuts (such as Command-period) use the
                // same guard as named Return/Escape, before focused buttons act.
                if self.activation.suppressed(&mut now)
                    && (matches!(action, DialogKeyAction::Default | DialogKeyAction::Cancel)
                        || matches!(
                            key_event.logical_key.as_ref(),
                            Key::Named(NamedKey::Enter | NamedKey::Escape) | Key::Character(" ")
                        ))
                {
                    return Update::none();
                }

                let command = match action {
                    DialogKeyAction::Default => self.content.default_command(self.key),
                    DialogKeyAction::Cancel => self.content.cancel_command(self.key),
                    DialogKeyAction::Widget | DialogKeyAction::Ignore => None,
                };

                if let Some(command) = command {
                    return Update::redraw_with(command);
                }
            }
            _ => {}
        }

        let update = self.root.handle_event(event);

        match update.message {
            Some(_) if self.activation.suppressed(&mut now) => Update::none(),
            Some(action) => self.content.activate(self.key, action),
            None => update.replace_message(None),
        }
    }
}

impl<C: DialogContent> WindowContent for DialogWindow<C> {
    fn definition(&self, theme: Option<WindowTheme>) -> WindowDefinition {
        WindowDefinition::new(self.key, self.content.title().into_owned())
            .icon(main_window_icon())
            .resizable(self.geometry.resizable)
            .surface_size(self.geometry.initial)
            .min_surface_size(self.geometry.minimum)
            .dialog(self.owner)
            .theme(theme)
    }

    fn accessibility_tree(
        &mut self,
        title: &str,
        fonts: &FontContext,
        width: f32,
        height: f32,
    ) -> GuiResult<AccessibilityTreeState> {
        widget_accessibility_tree(&mut self.root, title, fonts, width, height)
    }
}

impl<C: DialogContent> livesplit_gui::WindowPresentation for DialogWindow<C> {
    fn theme_changed(&mut self) {
        let appearance = self.appearance.get();
        if self.content.refresh_content() || appearance != self.painted_appearance {
            // Build before replacing so a mounted prompt field keeps its
            // editing controller. Guard timing and pending responses live here.
            self.root
                .replace_preserving_focus(self.content.build_root(appearance));
            self.painted_appearance = appearance;
        }
    }

    fn frame_request(&self) -> FrameRequest {
        self.root.frame_request()
    }

    fn present_native_switches(&mut self, switches: NativeSwitches<'_>) {
        // No dialog has a toggle yet, but one added later must be presented
        // natively like everywhere else instead of painting its own track.
        // The pass only collects geometry and returns no update.
        let _ = self.root.handle_event(switches.event());
    }

    fn inspect_label(&mut self, hit: LabelHit<'_>) {
        let _ = self.root.handle_event(Event::InspectLabel(hit));
    }

    fn present_native_text(&mut self, bodies: NativeTextBodies<'_>) {
        // Dialog fields (the text prompt's) are edited by the native text
        // editor where one exists, so their bodies must be presented. The
        // pass only collects geometry and returns no update.
        let _ = self.root.handle_event(bodies.event());
    }

    fn render(
        &mut self,
        canvas: &Canvas,
        fonts: &FontContext,
        width: f32,
        height: f32,
        state: RenderState,
    ) -> GuiResult<Option<LogicalSize<f64>>> {
        self.root
            .render(canvas, fonts, width, height, state)
            .map(|()| None)
    }

    fn ime_allowed(&self) -> bool {
        // Text prompt dialogs own a real OS window. If the window boundary does
        // not surface the focused text field's IME state, the application keeps
        // native IME disabled for that dialog even though the inner
        // `TextInput` is ready to handle `Event::Ime` updates.
        // Forwarding the scaffold's state here fixes all prompt-style dialogs,
        // including "Add Variable", without duplicating input-specific logic.
        self.root.ime_allowed()
    }

    fn ime_cursor_area(&self) -> Option<livesplit_gui::ImeCursorArea> {
        self.root.ime_cursor_area()
    }

    fn editing(&self) -> Option<EditingContext> {
        self.root.editing()
    }

    fn cursor_icon(&self) -> CursorIcon {
        self.root.cursor_icon()
    }
}

impl<C: DialogContent> WindowWidget for DialogWindow<C> {
    type Command = C::Command;

    fn handle_event(&mut self, event: Event<'_>) -> Update<C::Command> {
        self.handle_event_with_clock(event, Instant::now)
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> Update<C::Command> {
        let update = self.root.handle_accessibility_action(path, request);

        match update.message {
            Some(action) => self.content.activate(self.key, action),
            None => update.replace_message(None),
        }
    }
}
