//! Pointer/keyboard selection and explicit clipboard/context-menu actions.
//! Selection never changes document text. Link activation is delayed until a
//! release proves the gesture was a click, so dragging a link selects its text.

use crate::{
    EditingContext, FrameRequest, PopupValue, Window,
    graphics::{Point, Rect, text::Affinity},
    input::{CursorIcon, ElementState, MouseButton},
    markdown::selection::{Position, Selection},
    platform::input,
    text_input::editing::Availability,
    widgets::{
        Column, Event, PopupMenuEntry, PopupMenuHandle, ScrollRequest, Update, Widget,
        markdown::selection::{Drag, State},
        open_popup_menu,
    },
};
use std::time::Instant;

// Logical pixels: match the compact editing menus used by ordinary text fields.
const MENU_WIDTH: f64 = 188.0;
const COPY: usize = 0;
const SELECT_ALL: usize = 1;

impl State {
    pub fn focus(&mut self) -> bool {
        let changed = !self.view.focused.replace(true);
        self.reveal = false;
        changed
    }

    pub fn clear_focus(&mut self) -> bool {
        self.focus.reset();
        self.drag = None;
        self.reveal = false;
        let focused = self.view.focused.replace(false);
        let anchor = self.view.selection.get().anchor;
        // Discard the selected range on logical blur. Retain its origin as a
        // collapsed position so Shift-click can extend from it after ancestor
        // containers reconcile focus before delivering the pointer press.
        self.select(anchor, anchor) | focused
    }

    pub fn editing(&self, child_focused: bool) -> Option<EditingContext> {
        (self.view.focused.get() || child_focused).then(|| {
            EditingContext::new(
                self.focus.token(),
                Availability {
                    can_copy: !self.view.selection.get().is_empty(),
                    can_select_all: !self.index.is_empty(),
                    ..Availability::default()
                },
            )
        })
    }

    pub fn focused_rect(&self) -> Option<Rect> {
        (self.reveal && self.view.focused.get())
            .then(|| self.focus_caret())
            .flatten()
    }

    pub fn cursor(&self) -> CursorIcon {
        if self.pointer.is_some_and(|point| self.rect.contains(point)) {
            CursorIcon::Text
        } else {
            CursorIcon::Default
        }
    }

    pub fn captures_pointer(&self) -> bool {
        self.drag.is_some()
    }

    pub fn set_viewport(&mut self, viewport: Rect) {
        self.viewport = Some(viewport);
    }

    pub fn frame_request(&self) -> FrameRequest {
        let active = self.drag.as_ref().is_some_and(|drag| {
            let focus = self.view.selection.get().focus;
            let at_start = focus == Position::default()
                && self
                    .layouts
                    .first()
                    .is_some_and(|layout| drag.pointer().y <= layout.borrow().rect.top);
            let at_end = focus == self.index.end()
                && self
                    .layouts
                    .last()
                    .is_some_and(|layout| drag.pointer().y >= layout.borrow().rect.bottom);
            drag.is_selecting()
                && !at_start
                && !at_end
                && drag.pointer().x >= self.rect.left
                && drag.pointer().x <= self.rect.right
        });
        let outside = self.drag.as_ref().is_some_and(|drag| {
            self.viewport.is_some_and(|viewport| {
                !viewport.is_empty()
                    && (drag.pointer().y < viewport.top || drag.pointer().y > viewport.bottom)
            })
        });

        if outside && active {
            FrameRequest::animation()
        } else {
            FrameRequest::default()
        }
    }

    /// Select from `anchor` to `focus`, whose affinity is downstream until
    /// the caller sets another.
    pub fn select(&mut self, anchor: Position, focus: Position) -> bool {
        self.affinity = Affinity::Downstream;
        let selection = Selection {
            anchor: self.index.clamp(anchor),
            focus: self.index.clamp(focus),
        };

        self.view.selection.replace(selection) != selection
    }

    /// Select from `anchor` to `focus` for a request from outside the
    /// document's own keyboard and pointer handling, such as an assistive
    /// technology's. A following Up or Down starts from the new focus's own
    /// column rather than the one an earlier run of vertical movements kept,
    /// and the new focus is revealed as after keyboard movement.
    pub fn select_from_outside<T>(&mut self, anchor: Position, focus: Position) -> Update<T> {
        self.preferred_x = None;
        self.reveal = true;
        self.select(anchor, focus);
        Update {
            scroll_request: self
                .focus_caret()
                .map(|rect| ScrollRequest::ByAndReveal { delta: 0.0, rect }),
            ..Update::redraw()
        }
    }

    pub fn select_all(&mut self) -> bool {
        let focused = self.focus();
        self.preferred_x = None;
        self.select(Position::default(), self.index.end()) || focused
    }

    pub fn copy(&mut self) {
        let selection = self.view.selection.get();

        if !selection.is_empty() {
            let fragment = self.index.fragment(&self.document, selection);
            self.clipboard.write(&fragment.plain, &fragment.html);
        }
    }

    fn menu(&mut self, window: &Window, point: Point) -> bool {
        let entries = [
            if self.view.selection.get().is_empty() {
                PopupMenuEntry::disabled_action(COPY, self.labels.copy)
            } else {
                PopupMenuEntry::action(COPY, self.labels.copy)
            },
            if self.index.is_empty() {
                PopupMenuEntry::disabled_action(SELECT_ALL, self.labels.select_all)
            } else {
                PopupMenuEntry::action(SELECT_ALL, self.labels.select_all)
            },
        ];

        let opened = open_popup_menu(
            window,
            self.menu.clone(),
            PopupMenuHandle::new(entries),
            point,
            MENU_WIDTH,
            &self.popups,
        );

        self.menu_opened |= opened;
        opened
    }

    pub fn handle<T>(&mut self, content: &mut Column<T>, event: Event<'_>) -> Update<T> {
        if let Event::Edit {
            viewport: Some(viewport),
            ..
        } = &event
        {
            self.viewport = Some(*viewport);
        }

        match &event {
            Event::ModifiersChanged(modifiers) => self.modifiers = *modifiers,
            Event::PointerPosition { position } => self.pointer = Some(*position),
            Event::CursorLeft => self.pointer = None,
            Event::SelectionActive(active) => {
                return Update::redraw_if(self.view.window_active.replace(*active) != *active);
            }
            Event::WindowFocused(false) => self.drag = None,
            Event::Focused(false) => {
                let changed = self.clear_focus();
                let mut update = content.handle_event(event);
                update.needs_redraw |= changed;
                return update;
            }
            Event::PopupResult(result) => {
                if let Some(PopupValue::Menu(action)) = result.for_source(&self.menu) {
                    self.menu_opened = false;

                    return match action {
                        COPY => {
                            self.copy();
                            Update::none()
                        }
                        SELECT_ALL => {
                            content.clear_focus();
                            Update::redraw_if(self.select_all())
                        }
                        _ => Update::none(),
                    };
                }
            }
            Event::CursorMoved { position, .. } => {
                self.pointer = Some(*position);

                if let Some(update) = self.drag_to(content, *position) {
                    return update;
                }
            }
            Event::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                position: Some(point),
                click_settings,
                ..
            } if self.rect.contains(*point) => {
                if self.press_at(content, *point, *click_settings, Instant::now()) {
                    return Update::redraw();
                }
            }
            Event::Frame { .. } => {
                if let Some(update) = self.drag_frame() {
                    return update;
                }
            }
            Event::MouseInput {
                state: ElementState::Released,
                button: MouseButton::Left,
                window,
                click_settings,
                position,
            } => {
                // Release can carry the final position even if the OS coalesced
                // the last motion event. Finish hit testing before deciding
                // whether this was a link click or a selecting gesture.
                if let Some(point) = position
                    && self.drag.is_some()
                {
                    self.drag_to(content, *point);
                }

                if let Some(drag) = self.drag.take() {
                    if let Drag::Click { origin } = drag {
                        content.handle_event(Event::MouseInput {
                            state: ElementState::Pressed,
                            button: MouseButton::Left,
                            position: Some(origin),
                            window,
                            click_settings: *click_settings,
                        });
                        let mut update = content.handle_event(event);

                        if content.has_focus() {
                            self.clear_focus();
                        }

                        update.needs_redraw = true;
                        return update;
                    }

                    return Update::redraw();
                }
            }
            Event::MouseInput {
                state,
                button,
                position: Some(point),
                window,
                ..
            } if self.rect.contains(*point)
                && input::context_menu_mouse_requested(*state, *button) =>
            {
                content.clear_focus();
                self.focus();
                return Update::redraw_if(self.menu(window, *point));
            }
            Event::ContextMenu { window } if self.view.focused.get() || content.has_focus() => {
                let point = self
                    .caret(self.view.selection.get().focus)
                    .map_or(Point::new(self.rect.left, self.rect.top), |rect| {
                        Point::new(rect.left, rect.bottom)
                    });
                return Update::redraw_if(self.menu(window, point));
            }
            Event::KeyboardInput(key) if self.view.focused.get() || content.has_focus() => {
                if let Some(command) = input::document_command_for_key(key, self.modifiers)
                    && Self::handles_command(command)
                {
                    return self.command(content, command);
                }
            }
            Event::Edit { command, .. }
                if (self.view.focused.get() || content.has_focus())
                    && Self::handles_command(*command) =>
            {
                return self.command(content, *command);
            }

            _ => {}
        }

        content.handle_event(event)
    }
}
