//! Clipboard commands and the two-item edit menu for a single color swatch.
//! The owner supplies the active color, applies edits, and clears the menu focus
//! lease on blur. Publishing capabilities never reads the system clipboard.

use crate::{
    EditingContext, FrameRequest, PopupResult, PopupSourceId, PopupValue, TextClipboard, Window,
    accesskit::{Action, ActionData, ActionRequest, Node, Role},
    diagnostics,
    graphics::{Rect, color::editing::ColorValue},
    interaction::events::{KeyEvent, ModifiersState},
    text::{
        editing::bindings,
        editor::{
            EditCommand,
            editing::{Availability, Focus},
        },
    },
    widgets::{ContextMenuTrigger, Event, OverlayProducer, PopupMenuEntry, PopupMenuHandle},
};
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ColorMenuLabels {
    pub copy: &'static str,
    pub paste: &'static str,
}

/// Only the owner knows how to publish a changed value or confirm a copy.
pub enum ColorButtonEdit {
    Copied(bool),
    Paste(ColorValue),
    Menu(bool),
}

/// Entries are local to a fresh popup source on every opening.
const COPY: usize = 0;
const PASTE: usize = 1;

pub struct ColorButtonEditing {
    pub(crate) clipboard: TextClipboard,
    focus: Focus,
    modifiers: ModifiersState,
    labels: ColorMenuLabels,
    popups: OverlayProducer,
    menu: Option<PopupSourceId>,
    pending: Option<(Instant, ContextMenuTrigger)>,
}

impl ColorButtonEditing {
    pub fn new(
        clipboard: TextClipboard,
        labels: ColorMenuLabels,
        popups: &OverlayProducer,
    ) -> Self {
        Self {
            clipboard,
            focus: Focus::default(),
            modifiers: ModifiersState::default(),
            labels,
            popups: popups.clone(),
            menu: None,
            pending: None,
        }
    }

    /// The native Edit menu may retain a snapshot after focus has moved.
    pub fn blur(&mut self) {
        self.focus.reset();
        self.pending = None;
    }

    /// A menu takes native focus while open, so blur alone keeps its source.
    /// Replacing the bound stop or removing its owner must retire that source.
    pub(crate) fn reset_target(&mut self) {
        self.blur();
        if let Some(source) = self.menu.take()
            && let Err(error) = self.popups.request_popup_close(&source)
        {
            diagnostics::report(format_args!("Cannot close color edit menu: {error}"));
        }
    }

    pub fn context(&self, can_copy: bool) -> EditingContext {
        EditingContext::new(
            self.focus.token(),
            Availability {
                can_copy,
                can_paste: true,
                ..Availability::default()
            },
        )
    }

    pub fn frame_request(&self) -> FrameRequest {
        FrameRequest::deadline(self.pending.map(|(when, _)| when))
    }

    pub(crate) fn command(
        &self,
        command: EditCommand,
        color: Option<ColorValue>,
    ) -> Option<ColorButtonEdit> {
        match command {
            EditCommand::Copy => Some(ColorButtonEdit::Copied(
                self.clipboard.set_text(color?.to_string()),
            )),
            EditCommand::Paste => {
                ColorValue::from_hex(&self.clipboard.get_text()?).map(ColorButtonEdit::Paste)
            }
            _ => None,
        }
    }

    pub(crate) fn key(&self, key: &KeyEvent, color: Option<ColorValue>) -> Option<ColorButtonEdit> {
        self.command(bindings::command_for_key(key, self.modifiers)?, color)
    }

    pub(crate) fn menu_key(&self, key: &KeyEvent) -> bool {
        crate::interaction::bindings::context_menu_requested(key, self.modifiers)
    }

    pub(crate) fn modifiers(&mut self, modifiers: ModifiersState) {
        self.modifiers = modifiers;
    }

    /// Assistive clients can read/set hex directly or invoke the same named
    /// clipboard actions as a keyboard user opening the control's context menu.
    pub fn describe(node: &mut Node) {
        // AccessKit exposes a color well as a Windows button with a writable
        // Value pattern. An ordinary button's Value reports read-only.
        node.set_role(Role::ColorWell);
        node.add_action(Action::SetValue);
        node.add_action(Action::ShowContextMenu);
    }

    pub fn accessibility(
        &mut self,
        request: &ActionRequest,
        bounds: Rect,
    ) -> Option<ColorButtonEdit> {
        match (request.action, &request.data) {
            (Action::SetValue, Some(ActionData::Value(text))) => {
                ColorValue::from_hex(text).map(ColorButtonEdit::Paste)
            }
            (Action::ShowContextMenu, _) => {
                Some(self.request_menu(ContextMenuTrigger::Focus(bounds.center())))
            }
            _ => None,
        }
    }

    pub(crate) fn request_menu(&mut self, trigger: ContextMenuTrigger) -> ColorButtonEdit {
        self.pending
            .get_or_insert_with(|| (Instant::now(), trigger));
        ColorButtonEdit::Menu(true)
    }

    pub(crate) fn frame(&mut self, window: &Window, can_copy: bool) -> Option<ColorButtonEdit> {
        let (_, trigger) = self.pending.take()?;
        Some(self.open(window, trigger, can_copy))
    }

    fn open(
        &mut self,
        window: &Window,
        trigger: ContextMenuTrigger,
        can_copy: bool,
    ) -> ColorButtonEdit {
        // Logical width shared by the short edit menus for text and color.
        const WIDTH: f64 = 188.0;
        let make_copy = if can_copy {
            PopupMenuEntry::action
        } else {
            PopupMenuEntry::disabled_action
        };
        let menu = PopupMenuHandle::new([
            make_copy(COPY, self.labels.copy),
            PopupMenuEntry::action(PASTE, self.labels.paste),
        ]);
        let source = PopupSourceId::new();
        let opened =
            menu.open_overlay_context_menu(window, source.clone(), trigger, WIDTH, &self.popups);
        if opened {
            self.menu = Some(source);
        }
        ColorButtonEdit::Menu(opened)
    }

    pub(crate) fn result(
        &mut self,
        result: &PopupResult,
        color: Option<ColorValue>,
    ) -> Option<ColorButtonEdit> {
        let PopupValue::Menu(id) = result.for_source(self.menu.as_ref()?)? else {
            return None;
        };
        self.menu = None;
        self.command(
            match id {
                COPY => EditCommand::Copy,
                PASTE => EditCommand::Paste,
                _ => return None,
            },
            color,
        )
    }

    pub fn event(
        &mut self,
        event: &Event<'_>,
        focused: bool,
        bounds: Rect,
        color: impl Fn() -> Option<ColorValue>,
    ) -> Option<ColorButtonEdit> {
        match event {
            Event::ModifiersChanged(value) => self.modifiers(*value),
            Event::Focused(false) | Event::WindowFocused(false) => self.blur(),
            Event::KeyboardInput(key) if focused => return self.key(key, color()),
            Event::Edit { command, .. } if focused => return self.command(*command, color()),
            Event::Frame { window, .. } if self.pending.is_some() => {
                return self.frame(window, color().is_some());
            }
            Event::PopupResult(result) if self.menu.is_some() => {
                return self.result(result, color());
            }
            _ => {}
        }
        let (window, trigger) = ContextMenuTrigger::from_event(
            event,
            |point| bounds.contains(point),
            || focused.then_some(bounds),
        )?;
        Some(self.open(window, trigger, color().is_some()))
    }
}

impl Drop for ColorButtonEditing {
    fn drop(&mut self) {
        self.reset_target();
    }
}
