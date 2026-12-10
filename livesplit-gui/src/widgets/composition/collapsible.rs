//! Expandable widget sections and their local focus/layout/event forwarding.
//!
//! The caller owns content, labels, styles and messages. Shared UI-thread handles
//! control expansion; this module neither persists it nor creates native windows.

use crate::{
    AccessibilityBuilder, EditingContext, FontContext, FrameRequest, GuiResult, ImeCursorArea,
    accessibility::{add_tooltip_description, is_accessible_rect, rect_to_accesskit},
    graphics::{
        Canvas, Point, Rect,
        icons::{CHEVRON_DOWN_ICON, CHEVRON_RIGHT_ICON},
    },
    interaction::{
        bindings,
        events::{CursorIcon, ElementState, MouseButton},
        press::PressState,
    },
    widgets::{
        ButtonProps, ButtonStyle, ButtonVisualState, ContextMenuTrigger, DisclosureAction, Event,
        Icon, IconDefinition, IconStyle, Insets, Measure, OverlayProducer, PopupMenuActionMap,
        PopupMenuEntry, TabStart, Update, Widget, composition::disclosure_menu::DisclosureMenu,
        draw_button, merge_updates,
    },
};
use accesskit::{Action, ActionRequest, Node, NodeId, Role};
use std::{cell::RefCell, num::NonZeroUsize, rc::Rc, time::Instant};

#[derive(Clone)]
pub struct CollapsibleHandle(Rc<RefCell<bool>>);

impl CollapsibleHandle {
    pub fn new(expanded: bool) -> Self {
        Self(Rc::new(RefCell::new(expanded)))
    }

    pub fn get(&self) -> bool {
        *self.0.borrow()
    }

    pub fn set(&self, expanded: bool) -> bool {
        let mut current = self.0.borrow_mut();

        if *current == expanded {
            return false;
        }
        *current = expanded;
        true
    }

    pub fn toggle(&self) -> bool {
        let expanded = !self.get();
        self.set(expanded)
    }
}

#[derive(Clone)]
pub struct CollapsibleSectionStyle {
    pub button_style: ButtonStyle,
    pub icon_style: IconStyle,
    pub header_spacing: f32,
    pub content_padding: Insets,
}

pub struct CollapsibleSection<Message> {
    label: String,
    description: Option<String>,
    heading_level: Option<NonZeroUsize>,
    menu: Option<DisclosureMenu<Message>>,
    handle: CollapsibleHandle,
    style: CollapsibleSectionStyle,
    header: Box<dyn Widget<Message>>,
    content: Box<dyn Widget<Message>>,
    rect: Rect,
    header_rect: Rect,
    indicator_rect: Rect,
    header_content_rect: Rect,
    content_rect: Rect,
    cursor_position: Point,
    press: PressState,
}

impl<Message> CollapsibleSection<Message> {
    pub fn with_style<H, C>(
        label: impl Into<String>,
        handle: CollapsibleHandle,
        header: H,
        content: C,
        style: CollapsibleSectionStyle,
    ) -> Self
    where
        H: Widget<Message> + 'static,
        C: Widget<Message> + 'static,
    {
        Self {
            label: label.into(),
            description: None,
            heading_level: None,
            menu: None,
            handle,
            style,
            header: Box::new(header),
            content: Box::new(content),
            rect: Rect::new_empty(),
            header_rect: Rect::new_empty(),
            indicator_rect: Rect::new_empty(),
            header_content_rect: Rect::new_empty(),
            content_rect: Rect::new_empty(),
            cursor_position: Point::new(0.0, 0.0),
            press: PressState::default(),
        }
    }

    /// Attach the decorative header's help to the disclosure button. Its
    /// contents are drawn by the caller, while this button owns accessible focus.
    pub fn with_accessibility_description(mut self, description: Option<&str>) -> Self {
        self.description = description.map(str::to_owned);
        self
    }

    /// Include the disclosure in heading navigation when it introduces a
    /// titled section. Its button remains the sole keyboard focus target.
    pub fn with_heading_level(mut self, level: NonZeroUsize) -> Self {
        self.heading_level = Some(level);
        self
    }

    fn is_expanded(&self) -> bool {
        self.handle.get()
    }

    /// Add secondary actions to the full disclosure row. The builder receives
    /// its current expansion state and a fresh mapping for this opening's IDs.
    /// Primary activation and the single keyboard focus target stay with the row.
    pub fn with_context_menu(
        mut self,
        popups: &OverlayProducer,
        entries: impl Fn(
            bool,
            &mut PopupMenuActionMap<DisclosureAction<Message>>,
        ) -> Vec<PopupMenuEntry>
        + 'static,
    ) -> Self {
        self.menu = Some(DisclosureMenu::new(popups, entries));
        self
    }

    fn clear_nested_focus_state(&mut self) -> bool {
        // The header's own blur also drops its hover, unlike other controls'.
        let mut changed = self.press.reset();
        changed |= self.header.clear_focus();
        changed |= self.content.clear_focus();
        changed
    }

    fn focus_header(&mut self, focus_visible: bool) -> bool {
        // The disclosure row and its expanded content form a single focus
        // region. Whenever focus returns to the header itself, the expanded
        // subtree must be cleared first so we never end up reporting both the
        // header button and one of its descendants as focused at the same time
        // during tab traversal.
        let mut changed = self.clear_nested_focus_state();
        changed |= if focus_visible {
            self.press.focus_visibly()
        } else {
            self.press.set_hidden_focus(true)
        };
        changed
    }

    fn set_expanded(&mut self, expanded: bool) -> bool {
        let changed = self.handle.set(expanded);

        // An accessible expand or collapse can arrive while the header is
        // held down. The press began on the old state, so its release must
        // not toggle the section back.
        if changed {
            self.press.cancel_press();
        }

        if changed && !expanded {
            // An accessible collapse can arrive while keyboard focus is in an
            // editor below the button. Keep that user at the disclosure when
            // its body disappears, and leave focus elsewhere in the window alone.
            if self.content.has_focus() {
                self.press.focus_visibly();
            }
            let _ = self.content.clear_focus();
        }

        changed
    }

    fn measured_header_height(
        &mut self,
        fonts: &FontContext,
        available_width: f32,
    ) -> GuiResult<f32> {
        let style = &self.style.button_style;
        let indicator_width = self.style.icon_style.size;
        let content_width =
            (available_width - style.padding_x * 2.0 - indicator_width - self.style.header_spacing)
                .max(0.0);
        let header = self.header.measure(fonts, content_width)?;
        Ok((header.height.max(indicator_width) + style.padding_y * 2.0).max(style.min_height))
    }

    fn content_indent(&self) -> f32 {
        self.style.button_style.padding_x + self.style.icon_style.size + self.style.header_spacing
    }

    fn indicator_icon(&self) -> &'static IconDefinition {
        if self.is_expanded() {
            &CHEVRON_DOWN_ICON
        } else {
            &CHEVRON_RIGHT_ICON
        }
    }

    fn header_menu_event(&mut self, event: &Event<'_>) -> Option<Update<Message>> {
        let menu = self.menu.as_mut()?;
        if let Event::PopupResult(result) = event
            && let Some(action) = menu.finish(result)
        {
            return Some(match action {
                DisclosureAction::SetExpanded(expanded) => {
                    Update::redraw_if(self.set_expanded(expanded))
                }
                DisclosureAction::Message(message) => Update::with_message(message),
            });
        }

        let (window, trigger) = ContextMenuTrigger::from_event(
            event,
            |point| self.header_rect.contains(point),
            || self.press.focused().then_some(self.header_rect),
        )?;
        let opened = menu.open(window, trigger, self.header_rect, self.handle.get());
        let focused = self.focus_header(matches!(trigger, ContextMenuTrigger::Focus(_)));
        let mut update = self.header.handle_event(Event::CursorLeft);
        update.needs_redraw |= opened || focused;
        Some(update)
    }

    fn cancel_menu_request(&mut self) {
        if let Some(menu) = &mut self.menu {
            menu.pending = None;
        }
    }

    fn dispatch_to_children(&mut self, event: Event<'_>) -> Update<Message> {
        let header = self.header.handle_event(event.clone());
        if self.is_expanded() {
            merge_updates([header, self.content.handle_event(event)])
        } else {
            header
        }
    }
}

impl<Message> Widget<Message> for CollapsibleSection<Message> {
    fn handle_event(&mut self, event: Event<'_>) -> Update<Message> {
        if let Some(update) = self.header_menu_event(&event) {
            return update;
        }

        match event.clone() {
            Event::Frame { window, .. } => {
                // ShowContextMenu has already focused the header. Borrow the
                // window here and still deliver this frame to visible children
                // for native mounts, animation and other scheduled work.
                let opened = self.menu.as_mut().is_some_and(|menu| {
                    menu.pending.take().is_some()
                        && self.press.focused()
                        && menu.open(
                            window,
                            ContextMenuTrigger::Focus(self.header_rect.center()),
                            self.header_rect,
                            self.handle.get(),
                        )
                });
                let mut update = self.dispatch_to_children(event);
                update.needs_redraw |= opened;
                update
            }
            Event::Focused(focused) | Event::WindowFocused(focused) => {
                let button_changed = if focused {
                    false
                } else {
                    self.cancel_menu_request();
                    // A native menu can take window activation. Preserve the
                    // keyboard return target through selection or Escape.
                    if matches!(event, Event::WindowFocused(false))
                        && self.menu.as_ref().is_some_and(DisclosureMenu::visible)
                    {
                        self.press.pointer_left()
                    } else {
                        self.press.reset()
                    }
                };

                let mut update = self.dispatch_to_children(event);
                update.needs_redraw |= button_changed;
                update
            }

            Event::CursorMoved { position, .. } | Event::PointerPosition { position } => {
                self.cursor_position = position;
                let hover_changed = self.press.set_hover(self.header_rect.contains(position));
                let mut update = self.dispatch_to_children(event);
                update.needs_redraw |= hover_changed;
                update
            }
            Event::CursorLeft => {
                self.cursor_position = Point::new(f32::NEG_INFINITY, f32::NEG_INFINITY);
                let changed = self.press.pointer_left();
                let mut update = self.dispatch_to_children(event);
                update.needs_redraw |= changed;
                update
            }

            Event::MouseInput {
                state,
                button: MouseButton::Left,
                position,
                ..
            } => {
                self.cursor_position = position.unwrap_or(self.cursor_position);
                let over_header = self.header_rect.contains(self.cursor_position);
                if state == ElementState::Pressed && over_header {
                    // Set focus before recording the press, because focusing
                    // the header cancels the gesture of the previous target.
                    self.focus_header(false);
                    self.press.primary_button(state, true);
                    return Update::redraw();
                }

                // A release over the header after a blur leaves hover alone.
                // A release outside must still finish the header's click.
                let hovered = over_header && (self.press.pressed() || self.press.hovered());
                let click = self.press.primary_button(state, hovered);
                if over_header {
                    let expanded =
                        click.activation.is_some() && self.set_expanded(!self.is_expanded());
                    Update::redraw_if(expanded || click.changed)
                } else {
                    let mut content_update = if self.is_expanded() {
                        self.content.handle_event(event)
                    } else {
                        Update::none()
                    };

                    content_update.needs_redraw |= click.changed;
                    content_update
                }
            }

            Event::KeyboardInput(input)
                if self.press.focused() && bindings::button_activation(input) =>
            {
                Update::redraw_if(self.set_expanded(!self.is_expanded())).handled_key()
            }

            // The header owns its own focus. Its decorative children and an
            // unfocused body must not replay a scroll from some earlier click.
            Event::KeyboardInput(_) if self.press.focused() => Update::none(),
            Event::Scroll { .. } if self.is_expanded() => self.content.handle_event(event),
            Event::Scroll { .. } => Update::none(),
            _ => {
                let context_click = matches!(event, Event::MouseInput { state, button, .. }
                    if bindings::context_menu_mouse_requested(state, button));
                let mut update = self.dispatch_to_children(event);
                // A context click can focus a nested header or text field
                // without passing through Tab or a primary pointer press.
                if context_click && self.press.focused() && self.content.has_focus() {
                    self.cancel_menu_request();
                    update.needs_redraw |= self.press.blur();
                }
                update
            }
        }
    }

    fn append_accessibility(
        &self,
        builder: &mut AccessibilityBuilder,
        path: &mut Vec<usize>,
        nodes: &mut Vec<NodeId>,
    ) {
        if !is_accessible_rect(self.header_rect) {
            return;
        }

        let mut node = Node::new(Role::Button);
        node.set_label(&*self.label);
        if let Some(help) = &self.description {
            add_tooltip_description(&mut node, help);
        }
        node.set_bounds(rect_to_accesskit(self.header_rect));
        let expanded = self.is_expanded();
        node.set_expanded(expanded);
        node.add_action(Action::Click);
        node.add_action(Action::Focus);
        node.add_action(Action::Expand);
        node.add_action(Action::Collapse);
        if self.menu.is_some() {
            // Enter and Expand act on the disclosed content. Expose the menu
            // as a secondary action so this remains a disclosure button.
            node.add_action(Action::ShowContextMenu);
        }

        // The section path addresses the button, 0 its heading, and 1 the
        // content widget. Give the panel its own structural path so inserting
        // this reading boundary keeps the focused control and its actions stable.
        const PANEL_PATH: usize = 2;
        path.extend([0, 0]);
        node.set_children(builder.decorative_caption(|builder, roots| {
            self.header.append_accessibility(builder, path, roots);
        }));
        path.truncate(path.len() - 2);

        let mut children = Vec::new();
        if expanded {
            path.push(1);
            self.content
                .append_accessibility(builder, path, &mut children);
            path.pop();
        }

        let (node_id, panel_id) = if children.is_empty() {
            (builder.push_node(path, node, Vec::new()), None)
        } else {
            let mut panel = Node::new(Role::Group);
            panel.set_bounds(rect_to_accesskit(self.content_rect));
            let (button, panel) =
                builder.push_control_and_panel(path, node, PANEL_PATH, panel, children);
            (button, Some(panel))
        };

        if self.press.focused() {
            builder.set_focus(node_id);
        }

        if let Some(level) = self.heading_level {
            let mut heading = Node::new(Role::Heading);
            heading.set_bounds(rect_to_accesskit(self.header_rect));
            heading.set_level(level.get());
            heading.push_labelled_by(node_id);

            // The heading wraps the button in the reading tree. Give it the
            // decorative header's unused path so actions and focus still reach
            // the button at the section path, including after a collapse.
            path.push(0);
            nodes.push(builder.push_node(path, heading, vec![node_id]));
            path.pop();
        } else {
            nodes.push(node_id);
        }

        nodes.extend(panel_id);
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> Update<Message> {
        let Some((&index, rest)) = path.split_first() else {
            return match request.action {
                Action::Click => Update::redraw_if(self.set_expanded(!self.is_expanded())),
                Action::Expand => Update::redraw_if(self.set_expanded(true)),
                Action::Collapse => Update::redraw_if(self.set_expanded(false)),
                Action::ShowContextMenu => {
                    let Some(menu) = &mut self.menu else {
                        return Update::none();
                    };
                    menu.pending.get_or_insert_with(Instant::now);
                    self.focus_header(true);
                    Update::redraw()
                }
                Action::Focus => Update::redraw_if(self.focus_header(true)),
                Action::Blur => {
                    self.cancel_menu_request();
                    Update::redraw_if(self.press.reset())
                }
                _ => Update::none(),
            };
        };

        if index == 0 && request.action == Action::ScrollIntoView {
            return Update::reveal(self.header_rect);
        }

        if index == 1 && self.is_expanded() {
            let mut update = self.content.handle_accessibility_action(rest, request);

            // An accessible descendant can take focus without traversing past
            // the disclosure row. Relinquish the row only after the content
            // accepts focus, so Space/Enter reach that editor and a declined or
            // stale inner request leaves the current heading focused.
            if self.press.focused() && self.content.has_focus() {
                // Keyboard focus moves independently of the pointer. Keep the
                // row's geometric hover, but cancel any in-flight press so its
                // eventual release cannot collapse the newly focused editor.
                self.press.blur();
                self.cancel_menu_request();
                update.needs_redraw = true;
            }

            return update;
        }

        Update::none()
    }

    fn set_viewport(&mut self, viewport: Rect) {
        self.header.set_viewport(viewport);
        let visible = if self.is_expanded() {
            viewport
        } else {
            Rect::new_empty()
        };
        self.content.set_viewport(visible);
    }

    fn captures_pointer(&self) -> bool {
        self.header.captures_pointer() || (self.is_expanded() && self.content.captures_pointer())
    }

    fn tab_start(&self) -> Option<TabStart> {
        self.is_expanded()
            .then(|| self.content.tab_start())
            .flatten()
    }

    fn has_focus(&self) -> bool {
        self.press.focused() || self.content.has_focus()
    }

    fn clear_focus(&mut self) -> bool {
        self.cancel_menu_request();
        self.clear_nested_focus_state()
    }

    fn focus_first(&mut self) -> bool {
        self.focus_header(true)
    }

    fn focus_last(&mut self) -> bool {
        if self.is_expanded() && self.content.focus_last() {
            return true;
        }

        self.focus_header(true)
    }

    fn advance_focus_within(&mut self, backwards: bool) -> bool {
        self.cancel_menu_request();
        if self.is_expanded()
            && (self.content.has_focus()
                || (!self.press.focused() && self.content.tab_start().is_some()))
        {
            if self.content.advance_focus_within(backwards) {
                return true;
            }

            if backwards {
                // The enclosing focus traversal handles repaint after this focus handoff.
                let _ = self.content.clear_focus();
                return self.focus_first();
            }

            // The focused descendant was the last tabbable element inside this
            // section. Clear it before bubbling the focus move to the parent,
            // otherwise the parent may focus the next sibling while this stale
            // descendant still paints itself as focused.
            // The enclosing focus traversal handles repaint after this focus handoff.
            let _ = self.content.clear_focus();
            return false;
        }

        if self.press.focused() && !backwards && self.is_expanded() {
            self.press.set_hidden_focus(false);
            return self.content.focus_first();
        }

        if self.press.focused() {
            // Mirror the rest of the widget toolkit's focus contract: when a
            // widget can't satisfy a tab move internally and returns `false`,
            // it must first relinquish its own focus so the parent can hand
            // focus to a sibling without leaving two widgets visually focused.
            // The enclosing focus traversal handles repaint after this focus handoff.
            let _ = self.press.reset();
        }

        false
    }

    fn should_dispatch_tab_to_focused_child(&self, backwards: bool) -> bool {
        self.is_expanded()
            && self.content.has_focus()
            && self.content.should_dispatch_tab_to_focused_child(backwards)
    }

    fn frame_request(&self) -> FrameRequest {
        // Collapsed content receives no events, frame events included, so a
        // deadline or animation it requests could never be delivered and
        // would only wake the window. It asks again once expanded.
        let content = if self.is_expanded() {
            self.content.frame_request()
        } else {
            FrameRequest::default()
        };
        let pending = self.menu.as_ref().and_then(|menu| menu.pending);
        self.header
            .frame_request()
            .merge(content)
            .merge(FrameRequest::deadline(pending))
    }

    fn measure(&mut self, fonts: &FontContext, available_width: f32) -> GuiResult<Measure> {
        let header_height = self.measured_header_height(fonts, available_width)?;
        let content_left = self.content_indent() + self.style.content_padding.left;
        let content = if self.is_expanded() {
            self.content.measure(
                fonts,
                (available_width - content_left - self.style.content_padding.right).max(0.0),
            )?
        } else {
            Measure::default()
        };

        Ok(Measure {
            width: available_width.max(0.0),
            height: header_height
                + if self.is_expanded() {
                    self.style.content_padding.top
                        + content.height
                        + self.style.content_padding.bottom
                } else {
                    0.0
                },
        })
    }

    fn layout(&mut self, fonts: &FontContext, rect: Rect) -> GuiResult<()> {
        self.rect = rect;

        let header_height = self.measured_header_height(fonts, rect.width())?;
        let padding_x = self.style.button_style.padding_x;
        let padding_y = self.style.button_style.padding_y;
        self.header_rect = Rect::from_xywh(rect.left, rect.top, rect.width(), header_height);
        if let Some(menu) = &mut self.menu {
            menu.layout(self.header_rect);
        }

        let indicator_size = self.style.icon_style.size;

        self.indicator_rect = Rect::from_xywh(
            self.header_rect.left + padding_x,
            self.header_rect.top + (header_height - indicator_size) * 0.5,
            indicator_size,
            indicator_size,
        );

        self.header_content_rect = Rect::from_xywh(
            self.indicator_rect.right + self.style.header_spacing,
            self.header_rect.top + padding_y,
            (self.header_rect.width()
                - padding_x * 2.0
                - indicator_size
                - self.style.header_spacing)
                .max(0.0),
            (self.header_rect.height() - padding_y * 2.0).max(0.0),
        );

        self.header.layout(fonts, self.header_content_rect)?;

        let content_y = self.header_rect.bottom + self.style.content_padding.top;
        // Expanded content should align with the header text, not with the raw
        // left edge of the disclosure row. The chevron effectively reserves a
        // leading indentation level for the label, so mirroring that offset for
        // the content keeps the section body visually grouped under the title
        // instead of hanging under the chevron.
        let content_left = self.content_indent() + self.style.content_padding.left;

        self.content_rect = Rect::from_xywh(
            rect.left + content_left,
            content_y,
            (rect.width() - content_left - self.style.content_padding.right).max(0.0),
            (rect.height()
                - self.header_rect.height()
                - self.style.content_padding.top
                - self.style.content_padding.bottom)
                .max(0.0),
        );

        if self.is_expanded() {
            self.content.layout(fonts, self.content_rect)?;
        }

        Ok(())
    }

    fn draw(&mut self, canvas: &Canvas, fonts: &FontContext, caret_visible: bool) -> GuiResult<()> {
        // Header geometry is already measured; only the drawing side effect is needed.
        let _ = draw_button(
            canvas,
            fonts,
            &self.style.button_style,
            ButtonProps {
                label: "",
                rect: self.header_rect,
                state: ButtonVisualState {
                    hovered: self.press.hovered() || self.press.focus_visible(),
                    pressed: self.press.pressed() && self.press.hovered(),
                },
                enabled: true,
                focused: self.press.focused() && self.press.focus_visible(),
            },
        );

        let mut icon = Icon::from_definition(self.indicator_icon())
            .expect("collapsible section disclosure icon should be valid")
            .with_style(self.style.icon_style.clone());
        <Icon as Widget<Message>>::layout(&mut icon, fonts, self.indicator_rect)?;
        <Icon as Widget<Message>>::draw(&mut icon, canvas, fonts, false)?;

        self.header.draw(canvas, fonts, caret_visible)?;

        if self.is_expanded() {
            self.content.draw(canvas, fonts, caret_visible)?;
        }

        Ok(())
    }

    fn ime_allowed(&self) -> bool {
        self.is_expanded() && self.content.ime_allowed()
    }

    fn ime_cursor_area(&self) -> Option<ImeCursorArea> {
        self.is_expanded()
            .then(|| self.content.ime_cursor_area())
            .flatten()
    }

    fn contains_focused_text(&self, position: Point) -> bool {
        self.is_expanded() && self.content.contains_focused_text(position)
    }

    fn editing(&self) -> Option<EditingContext> {
        self.is_expanded().then(|| self.content.editing()).flatten()
    }

    fn focused_rect(&self) -> Option<Rect> {
        if self.press.focused() {
            Some(self.header_rect)
        } else if self.is_expanded() {
            self.content.focused_rect()
        } else {
            None
        }
    }

    fn cursor_icon(&self) -> CursorIcon {
        if self.press.hovered() {
            CursorIcon::Pointer
        } else if self.is_expanded() {
            self.content.cursor_icon()
        } else {
            CursorIcon::Default
        }
    }
}

#[cfg(test)]
mod tests {
    //! Windowless disclosure hover, focus transfer and pending-press cancellation.
    //! The fixture owns focus state only; editor input and native windows belong
    //! to the text-input integration tests and platform backends respectively.

    use crate::{
        AccessibilityBuilder, ClickSettings, FontContext, FrameRequest, PopupCommandQueue,
        PopupResult, PopupValue, ScrollFrame, Window,
        accessibility::rect_to_accesskit,
        appearance::theme::Appearance,
        graphics::{Point, Rect, text::FontMgr},
        interaction::events::{CursorIcon, ElementState, MouseButton},
        popup::{PopupCommand, PopupOpen},
        widgets::{
            CollapsibleHandle, CollapsibleSection, CollapsibleSectionStyle, DisclosureAction,
            Event, IconStyle, Insets, PopupMenuEntry, PopupMenuInitialSelection, TextBlock, Toggle,
            ToggleHandle, Update, Widget,
        },
    };
    use accesskit::{Action, ActionRequest, NodeId, Role, TreeId};
    use std::{cell::Cell, num::NonZeroUsize, rc::Rc, time::Instant};

    #[derive(Default)]
    struct FocusProbe {
        focused: bool,
    }

    impl Widget<()> for FocusProbe {
        fn handle_event(&mut self, _: Event<'_>) -> Update<()> {
            Update::none()
        }

        fn handle_accessibility_action(
            &mut self,
            path: &[usize],
            request: &ActionRequest,
        ) -> Update<()> {
            if path.is_empty() && request.action == Action::Focus {
                self.focused = true;
            }

            // Focus transfer itself has no repaint in this fixture. The row's
            // own focus/pressed chrome must still invalidate its previous state.
            Update::none()
        }

        fn has_focus(&self) -> bool {
            self.focused
        }

        fn clear_focus(&mut self) -> bool {
            let changed = self.focused;
            self.focused = false;
            changed
        }
    }

    #[test]
    fn accessible_content_focus_preserves_hover_and_cancels_disclosure_press() {
        // Logical points: the complete disclosure row and body fit on the surface.
        const SIZE: (f32, f32) = (400.0, 220.0);

        for pending_press in [false, true] {
            let expanded = CollapsibleHandle::new(true);
            let mut section = CollapsibleSection::with_style(
                "fixture.section",
                expanded.clone(),
                FocusProbe::default(),
                FocusProbe::default(),
                CollapsibleSectionStyle {
                    button_style: Appearance::Dark.button_style(),
                    icon_style: IconStyle::default(),
                    header_spacing: 0.0,
                    content_padding: Insets::default(),
                },
            );

            section
                .layout(
                    &FontContext::new(FontMgr::new()),
                    Rect::from_wh(SIZE.0, SIZE.1),
                )
                .unwrap();

            assert!(section.focus_first());

            let position = section.header_rect.center();
            section.handle_event(Event::PointerPosition { position });
            assert_eq!(section.cursor_icon(), CursorIcon::Pointer);

            // Seed a press already in progress. Its cancellation is a local
            // state transition and does not require a native MouseInput window.
            if pending_press {
                section.press.primary_button(ElementState::Pressed, true);
            }
            let update = section.handle_accessibility_action(
                &[1],
                &ActionRequest {
                    action: Action::Focus,
                    target_tree: TreeId::ROOT,
                    target_node: NodeId(0),
                    data: None,
                },
            );

            assert!(update.needs_redraw);
            assert!(section.content.has_focus());
            assert!(!section.press.focused() && !section.press.focus_visible());
            assert!(
                !section.press.pressed(),
                "a later release must not activate the old row"
            );
            assert!(expanded.get());

            // No pointer refresh occurs after the focus request. The same
            // geometric hover must keep both highlighting and the hand cursor.
            assert!(section.press.hovered());
            assert_eq!(section.cursor_icon(), CursorIcon::Pointer);
        }
    }

    /// A section of focus probes, laid out with its header under the
    /// pointer.
    #[track_caller]
    fn probe_section(expanded: CollapsibleHandle) -> CollapsibleSection<()> {
        let mut section = CollapsibleSection::with_style(
            "fixture.section",
            expanded,
            FocusProbe::default(),
            FocusProbe::default(),
            CollapsibleSectionStyle {
                button_style: Appearance::Dark.button_style(),
                icon_style: IconStyle::default(),
                header_spacing: 0.0,
                content_padding: Insets::default(),
            },
        );
        section
            .layout(
                &FontContext::new(FontMgr::new()),
                Rect::from_wh(400.0, 220.0),
            )
            .unwrap();
        let position = section.header_rect.center();
        section.handle_event(Event::PointerPosition { position });
        section
    }

    fn primary(section: &mut CollapsibleSection<()>, state: ElementState) -> Update<()> {
        primary_at(section, state, section.header_rect.center())
    }

    fn primary_at(
        section: &mut CollapsibleSection<()>,
        state: ElementState,
        position: Point,
    ) -> Update<()> {
        let window = Window::for_widget_test();
        section.handle_event(Event::MouseInput {
            state,
            button: MouseButton::Left,
            position: Some(position),
            window: &window,
            click_settings: ClickSettings::SINGLE,
        })
    }

    fn right_click(section: &mut CollapsibleSection<()>, window: &Window, position: Point) {
        for state in [ElementState::Pressed, ElementState::Released] {
            section.handle_event(Event::MouseInput {
                state,
                button: MouseButton::Right,
                position: Some(position),
                window,
                click_settings: ClickSettings::SINGLE,
            });
        }
    }

    #[test]
    fn a_release_away_from_the_header_cancels_the_disclosure_click() {
        let expanded = CollapsibleHandle::new(true);
        let mut section = probe_section(expanded.clone());
        primary(&mut section, ElementState::Pressed);

        let header = section.header_rect;
        let outside = Point::new(header.center_x(), header.bottom + header.height());
        primary_at(&mut section, ElementState::Released, outside);
        assert!(expanded.get());
        assert!(!section.press.pressed());

        primary(&mut section, ElementState::Released);
        assert!(expanded.get());
    }

    fn action(action: Action) -> ActionRequest {
        ActionRequest {
            action,
            target_tree: TreeId::ROOT,
            target_node: NodeId(0),
            data: None,
        }
    }

    #[test]
    fn header_context_actions_are_independent_of_primary_activation() {
        let expanded = CollapsibleHandle::new(false);
        let queue = PopupCommandQueue::new();
        let window = Window::for_popup_test();
        let mut section = probe_section(expanded.clone()).with_context_menu(
            &queue.producer(),
            |expanded, actions| {
                vec![
                    PopupMenuEntry::action(
                        actions.insert(DisclosureAction::SetExpanded(!expanded)),
                        "disclosure",
                    ),
                    PopupMenuEntry::action(
                        actions.insert(DisclosureAction::Message(())),
                        "command",
                    ),
                ]
            },
        );
        let position = section.header_rect.center();
        right_click(&mut section, &window, position);
        let command = queue.select_menu_item_for_test("command").unwrap();
        assert!(section.has_focus());
        assert!(!expanded.get());
        assert!(
            section
                .handle_event(Event::PopupResult(&command))
                .message
                .is_some()
        );
        assert!(!expanded.get());

        section.handle_event(Event::ContextMenu { window: &window });
        let expand = queue.select_menu_item_for_test("disclosure").unwrap();
        assert!(
            section
                .handle_event(Event::PopupResult(&command))
                .message
                .is_none()
        );
        section.handle_event(Event::PopupResult(&expand));
        assert!(expanded.get());
        section.handle_accessibility_action(&[], &action(Action::ShowContextMenu));
        assert!(section.frame_request().deadline.is_some());
        assert!(expanded.get());
        section.handle_event(Event::Focused(false));
        assert_eq!(section.frame_request(), FrameRequest::default());

        primary(&mut section, ElementState::Pressed);
        primary(&mut section, ElementState::Released);
        assert!(!expanded.get());
    }

    #[test]
    fn assistive_open_delivers_the_frame_and_keeps_focus_through_menu_dismissal() {
        struct CountFrames(Rc<Cell<u32>>);

        impl Widget<()> for CountFrames {
            fn handle_event(&mut self, event: Event<'_>) -> Update<()> {
                if matches!(event, Event::Frame { .. }) {
                    self.0.set(self.0.get() + 1);
                }
                Update::none()
            }
        }

        let window = Window::for_popup_test();
        for select in [false, true] {
            let queue = PopupCommandQueue::new();
            let mut section = probe_section(CollapsibleHandle::new(true)).with_context_menu(
                &queue.producer(),
                |_, actions| {
                    vec![PopupMenuEntry::action(
                        actions.insert(DisclosureAction::Message(())),
                        "command",
                    )]
                },
            );
            let header = Rc::new(Cell::new(0));
            let body = Rc::new(Cell::new(0));
            section.header = Box::new(CountFrames(header.clone()));
            section.content = Box::new(CountFrames(body.clone()));

            section.handle_accessibility_action(&[], &action(Action::ShowContextMenu));
            section.handle_event(Event::Frame {
                now: Instant::now(),
                window: &window,
                scroll: ScrollFrame::for_widget_test(),
            });
            assert_eq!((header.get(), body.get()), (1, 1));
            assert_eq!(section.frame_request(), FrameRequest::default());
            let commands = queue.drain();
            let [
                PopupCommand::Open {
                    popup:
                        PopupOpen::Menu {
                            source_id, request, ..
                        },
                },
            ] = &commands[..]
            else {
                panic!("one assistive request opens one menu");
            };
            assert_eq!(
                request.initial_selection,
                PopupMenuInitialSelection::FirstSelectable
            );
            let [PopupMenuEntry::Action { id, .. }] = &request.entries[..] else {
                panic!("the fixture supplies one selectable row");
            };

            // Simulate native activation passing to the menu and back. Escape
            // dismisses it without delivering a result to the header.
            let visible = source_id.visible(&Rc::default()).unwrap();
            section.handle_event(Event::WindowFocused(false));
            drop(visible);
            if select {
                let result = PopupResult::new(source_id.clone(), PopupValue::Menu(*id));
                assert!(
                    section
                        .handle_event(Event::PopupResult(&result))
                        .message
                        .is_some()
                );
            }
            section.handle_event(Event::WindowFocused(true));
            assert_eq!(section.focused_rect(), Some(section.header_rect));
            assert!(section.press.focus_visible());
        }
    }

    #[test]
    fn right_clicking_a_nested_heading_transfers_focus_from_the_parent() {
        let queue = PopupCommandQueue::new();
        let mut parent = probe_section(CollapsibleHandle::new(true));
        let mut nested = probe_section(CollapsibleHandle::new(false)).with_context_menu(
            &queue.producer(),
            |_, actions| {
                vec![PopupMenuEntry::action(
                    actions.insert(DisclosureAction::Message(())),
                    "nested",
                )]
            },
        );
        let fonts = FontContext::new(FontMgr::new());
        nested.layout(&fonts, parent.content_rect).unwrap();
        let nested_header = nested.header_rect;
        parent.content = Box::new(nested);
        parent.focus_first();

        right_click(
            &mut parent,
            &Window::for_popup_test(),
            nested_header.center(),
        );
        assert_eq!(parent.focused_rect(), Some(nested_header));
        assert!(!parent.press.focused());
        let result = queue.select_menu_item_for_test("nested").unwrap();
        assert!(
            parent
                .handle_event(Event::PopupResult(&result))
                .message
                .is_some()
        );
    }

    #[test]
    fn an_accessible_collapse_cancels_a_held_header_press() {
        for content_focused in [false, true] {
            let expanded = CollapsibleHandle::new(true);
            let mut section = probe_section(expanded.clone());

            // The header is held down, and focus either stays on it or
            // moves past it into the content while it stays pressed.
            primary(&mut section, ElementState::Pressed);
            if content_focused {
                section.focus_first();
                section.press.primary_button(ElementState::Pressed, true);
                section.advance_focus_within(false);
                section.handle_accessibility_action(&[1], &action(Action::Focus));
                assert!(section.content.has_focus());
            }
            assert!(section.press.pressed(), "content_focused={content_focused}");

            section.handle_accessibility_action(&[], &action(Action::Collapse));
            assert!(!expanded.get());
            if content_focused {
                assert!(section.press.focused() && section.press.focus_visible());
            }

            primary(&mut section, ElementState::Released);
            assert!(
                !expanded.get(),
                "the held press must not expand the section again on release                  (content_focused={content_focused})"
            );
        }
    }

    #[test]
    fn a_release_after_blur_does_not_hover_the_header_again() {
        let mut section = probe_section(CollapsibleHandle::new(true));
        primary(&mut section, ElementState::Pressed);
        assert!(section.press.hovered());

        // Blurring drops the header's hover too, though the pointer is
        // still over it.
        section.handle_event(Event::Focused(false));
        assert!(!section.press.hovered());

        assert!(!primary(&mut section, ElementState::Released).needs_redraw);
        assert!(!section.press.hovered());
        assert_ne!(section.cursor_icon(), CursorIcon::Pointer);
    }

    #[test]
    fn disclosure_actions_keep_focus_at_the_heading_when_its_editor_disappears() {
        let appearance = Appearance::Dark;
        let bounds = Rect::from_wh(400.0, 220.0);
        let fonts = FontContext::new(FontMgr::new());
        let mut section = CollapsibleSection::with_style(
            "fixture.section",
            CollapsibleHandle::new(true),
            TextBlock::new("fixture.section", appearance.body_text_style()),
            Toggle::<()>::new_with_style(
                "fixture.editor",
                ToggleHandle::new(false),
                appearance.toggle_style(),
            ),
            CollapsibleSectionStyle {
                button_style: appearance.button_style(),
                icon_style: IconStyle::default(),
                header_spacing: 0.0,
                content_padding: Insets::default(),
            },
        )
        .with_heading_level(NonZeroUsize::MIN);
        section.layout(&fonts, bounds).unwrap();

        let snapshot = |section: &CollapsibleSection<()>| {
            let mut builder = AccessibilityBuilder::new("fixture", bounds);
            let mut nodes = Vec::new();
            section.append_accessibility(&mut builder, &mut Vec::new(), &mut nodes);
            builder.finish(nodes).into_parts()
        };
        let (tree, paths) = snapshot(&section);
        let (button, disclosure) = tree
            .nodes
            .iter()
            .find(|(_, n)| n.role() == Role::Button)
            .unwrap();
        let caption: String = tree
            .nodes
            .iter()
            .filter(|(_, n)| n.role() == Role::TextRun)
            .filter_map(|(_, n)| n.value())
            .collect();
        assert_eq!(caption, "fixture.section");
        let [initial_panel] = disclosure.controls() else {
            panic!("the expanded disclosure controls one panel");
        };
        let (editor, _) = tree
            .nodes
            .iter()
            .find(|(_, n)| n.label() == Some("fixture.editor"))
            .unwrap();
        let request = |target_node, action| ActionRequest {
            action,
            target_tree: TreeId::ROOT,
            target_node,
            data: None,
        };
        section.handle_accessibility_action(&paths[editor], &request(*editor, Action::Focus));
        assert_eq!(snapshot(&section).0.focus, *editor);

        for (action, expanded, changed) in [
            (Action::Collapse, false, true),
            (Action::Collapse, false, false),
            (Action::Expand, true, true),
            (Action::Expand, true, false),
        ] {
            let update =
                section.handle_accessibility_action(&paths[button], &request(*button, action));
            assert_eq!(update.needs_redraw, changed);
            section.layout(&fonts, bounds).unwrap();
            let (tree, _) = snapshot(&section);
            assert_eq!(tree.focus, *button);
            let (_, node) = tree.nodes.iter().find(|(id, _)| id == button).unwrap();
            assert_eq!(node.is_expanded(), Some(expanded));
            assert!(node.supports_action(action));
            let group = tree.nodes.iter().find(|(_, n)| n.role() == Role::Group);
            assert_eq!(group.is_some(), expanded);
            if let Some((id, group)) = group {
                assert_eq!(id, initial_panel);
                assert_eq!(group.children(), &[*editor]);
                assert_eq!(group.labelled_by(), &[*button]);
                assert_eq!(node.controls(), &[*id]);
                assert_eq!(
                    group.bounds(),
                    Some(rect_to_accesskit(section.content_rect))
                );
                assert!(!group.supports_action(Action::Focus));
            } else {
                assert!(node.controls().is_empty());
            }
            assert_eq!(tree.nodes.iter().any(|(id, _)| id == editor), expanded);
        }
    }

    /// Content that always wants another animation frame.
    struct Animating;

    impl Widget<()> for Animating {
        fn handle_event(&mut self, _: Event<'_>) -> Update<()> {
            Update::none()
        }

        fn frame_request(&self) -> FrameRequest {
            FrameRequest::animation()
        }
    }

    #[test]
    fn collapsed_content_requests_no_frames_it_would_not_receive() {
        let expanded = CollapsibleHandle::new(false);
        let section = CollapsibleSection::with_style(
            "fixture.section",
            expanded.clone(),
            FocusProbe::default(),
            Animating,
            CollapsibleSectionStyle {
                button_style: Appearance::Dark.button_style(),
                icon_style: IconStyle::default(),
                header_spacing: 0.0,
                content_padding: Insets::default(),
            },
        );

        assert_eq!(section.frame_request(), FrameRequest::default());
        assert!(expanded.toggle());
        assert_eq!(section.frame_request(), FrameRequest::animation());
    }
}
