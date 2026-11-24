//! Named action controls with shared tooltips and explicit menu activation.
//!
//! Button owns interaction, painting and accessibility; tooltip state owns help
//! timing. Callers supply both the button's accessible label through ButtonData
//! and a tooltip reader, plus styles and a weak popup producer. Menu ownership
//! never retains a native window: owner-dependent work runs during input/Frame.

use crate::{
    AccessibilityBuilder, FontContext, FrameRequest, GuiResult, PopupCommandProducer,
    PopupQueueClosed, PopupSourceId, Window, diagnostics,
    graphics::{Canvas, Rect},
    interaction::events::CursorIcon,
    widgets::{
        Button, ButtonData, ButtonEnabledHandle, ButtonStyle, ButtonVisualState,
        ContextMenuTrigger, Event, IconDefinition, IconParseError, IconStyle, Measure,
        PopupMenuHandle, TooltipStyle, Update, Widget,
        overlays::{
            anchored::AnchoredPopup,
            tooltip::{label::Help, state::State as TooltipState},
        },
    },
};
use accesskit::{Action, ActionRequest, NodeId};
use std::{cell::Cell, rc::Rc, time::Instant};

#[cfg(test)]
mod tests;

type OpenPanel =
    dyn Fn(PopupSourceId, &Window, Rect, &PopupCommandProducer) -> Result<(), PopupQueueClosed>;

enum PopupTarget {
    Menu {
        handle: PopupMenuHandle,
        source: PopupSourceId,
        width: f64,
    },
    Panel {
        anchor: AnchoredPopup,
        open: Box<OpenPanel>,
    },
}

/// One UI-thread return address for an anchored panel. When an owned modal
/// finishes, request one opening at the button's current laid-out rectangle.
/// The owner must wake its event loop after requesting the return.
#[derive(Clone, Default)]
pub struct PanelReturn(Rc<Cell<Option<Instant>>>);

impl PanelReturn {
    /// Coalesce repeated requests. A removed button can no longer consume
    /// the request, so a stale address cannot open an unrelated editor.
    pub fn request(&self) {
        self.0.set(Some(Instant::now()));
    }
}

struct PopupBinding {
    return_to: Option<PanelReturn>,
    target: PopupTarget,
    pending: Option<Instant>,
}

/// Wrap an existing styled button without changing its measurement or unfocused
/// paint. The explicit tooltip reader may follow the same live labels as its data.
/// The caller's panel factory receives the same endpoint it registered with.
/// Built-in widget requests use only its overlay publishing capability.
pub struct ActionButton<T> {
    button: Button<T>,
    tooltip: TooltipState,
    tooltip_text: fn(&T) -> &str,
    popups: PopupCommandProducer,
    popup: Option<PopupBinding>,
    style_reader: Option<Box<dyn Fn() -> ButtonStyle>>,
}

impl<T: ButtonData + Clone> ActionButton<T> {
    /// Both the named action and its help reader are mandatory, even for icons.
    /// The reader must be a side-effect-free query; unchanged text allocates nothing.
    /// Return empty help for labelled controls whose visible name is sufficient;
    /// they retain menu activation without scheduling or opening a tooltip.
    pub fn new(
        button: Button<T>,
        tooltip: fn(&T) -> &str,
        style: TooltipStyle,
        popups: &PopupCommandProducer,
    ) -> Self {
        let help = TooltipState::new(tooltip(button.data()), style, popups.as_ref());
        Self {
            button,
            tooltip: help,
            tooltip_text: tooltip,
            popups: popups.clone(),
            popup: None,
            style_reader: None,
        }
    }

    /// Share enabled state with the action owner without replacing this control.
    pub fn with_enabled_handle(mut self, enabled: ButtonEnabledHandle) -> Self {
        self.button = self.button.with_enabled_handle(enabled);
        self
    }

    /// Read live caller-owned paint without replacing the control. The reader
    /// must be side-effect-free; geometry changes require the owner's normal
    /// layout invalidation. Unchanged reads allocate nothing.
    pub fn with_style_reader(mut self, style: impl Fn() -> ButtonStyle + 'static) -> Self {
        self.style_reader = Some(Box::new(style));
        self
    }

    /// Retain the named action for owners that inspect its identity.
    pub fn data(&self) -> &T {
        self.button.data()
    }

    fn sync_style(&mut self) {
        if let Some(read) = &self.style_reader {
            self.button.set_style(read());
        }
    }

    fn sync_help(&mut self) -> bool {
        let description = (self.tooltip_text)(self.button.data());
        if description.is_empty() {
            self.tooltip.set_text("")
        } else {
            self.tooltip
                .set_help(Help::new(self.button.clipped_label(), description))
        }
    }

    /// Use a decorative icon while retaining the required action name and help.
    /// Compile geometry once; colors may follow caller-owned live state without
    /// rebuilding the control or allocating on unchanged frames. Icon-only help
    /// appears immediately so the action's name is available without waiting.
    pub fn with_icon(
        mut self,
        definition: &'static IconDefinition,
        style: impl Fn(ButtonVisualState, bool) -> IconStyle + 'static,
    ) -> Result<Self, IconParseError> {
        self.button = self.button.with_icon(definition, style)?;
        self.tooltip.style = self.tooltip.style.clone().for_icon();
        Ok(self)
    }

    /// Open at the click position, or at the button center for keyboard and
    /// accessibility activation.
    pub fn with_menu(mut self, handle: PopupMenuHandle, source: PopupSourceId, width: f64) -> Self {
        source.observe_expansion();
        self.button = self.button.opens_menu();
        self.popup = Some(PopupBinding {
            return_to: None,
            target: PopupTarget::Menu {
                handle,
                source,
                width,
            },
            pending: None,
        });
        self
    }

    /// Open a custom editor anchored to this button. Mouse, keyboard and
    /// assistive activation all supply the same button rectangle. The native
    /// window is borrowed only for this call.
    pub fn with_popup(
        self,
        source: PopupSourceId,
        open: impl Fn(
            PopupSourceId,
            &Window,
            Rect,
            &PopupCommandProducer,
        ) -> Result<(), PopupQueueClosed>
        + 'static,
    ) -> Self {
        self.with_panel_return(source, None, open)
    }

    /// Bind an anchored editor and, optionally, the return address used by
    /// a modal that temporarily takes over from it.
    pub fn with_panel_return(
        mut self,
        source: PopupSourceId,
        return_to: Option<PanelReturn>,
        open: impl Fn(
            PopupSourceId,
            &Window,
            Rect,
            &PopupCommandProducer,
        ) -> Result<(), PopupQueueClosed>
        + 'static,
    ) -> Self {
        source.observe_expansion();
        self.button = self.button.opens_dialog();
        self.popup = Some(PopupBinding {
            return_to,
            target: PopupTarget::Panel {
                anchor: AnchoredPopup::new(source, self.popups.as_ref()),
                open: Box::new(open),
            },
            pending: None,
        });
        self
    }

    fn popup_source(&self) -> Option<&PopupSourceId> {
        Some(match &self.popup.as_ref()?.target {
            PopupTarget::Menu { source, .. } => source,
            PopupTarget::Panel { anchor, .. } => &anchor.source,
        })
    }

    fn panel_return(&self) -> Option<&PanelReturn> {
        self.popup
            .as_ref()?
            .return_to
            .as_ref()
            .filter(|_| self.button.is_enabled() && !self.tooltip.rect.is_empty())
    }

    fn take_panel_return(&self) -> bool {
        self.panel_return()
            .is_some_and(|request| request.0.take().is_some())
    }

    fn cancel_pending(&mut self) -> bool {
        self.popup
            .as_mut()
            .is_some_and(|menu| menu.pending.take().is_some())
    }

    /// Composite menus retain their own arrow-key routing and descendant tooltip
    /// lifetime. Their cells still use this named control's cached icon and paint.
    pub(crate) fn draw_composite(
        &mut self,
        canvas: &Canvas,
        fonts: &FontContext,
        rect: Rect,
        hovered: bool,
        focused: bool,
    ) -> GuiResult<()> {
        self.button
            .draw_composite(canvas, fonts, rect, hovered, focused)
    }

    fn defer_keyboard_open(&mut self) {
        if let Some(menu) = &mut self.popup {
            // Keyboard/accessibility callbacks carry no native owner. A concrete
            // immediate deadline requests exactly one Frame to borrow that owner;
            // repaint alone does not guarantee the callback will arrive.
            menu.pending = Some(Instant::now());
        }
    }

    fn open_popup(&mut self, window: &Window, trigger: ContextMenuTrigger) -> bool {
        let Some(menu) = &mut self.popup else {
            return false;
        };
        menu.pending = None;
        if let Some(return_to) = &menu.return_to {
            return_to.0.take();
        }
        self.tooltip.close_tooltip();

        match &mut menu.target {
            PopupTarget::Panel { anchor, open } => {
                let rect = self.tooltip.rect;
                anchor.open(rect, |source, _| {
                    open(source, window, rect, &self.popups)
                        .inspect_err(|error| {
                            diagnostics::report(format_args!("Cannot open popup panel: {error}"))
                        })
                        .is_ok()
                })
            }
            PopupTarget::Menu {
                handle,
                source,
                width,
            } => handle.open_overlay_context_menu(
                window,
                source.clone(),
                trigger,
                *width,
                self.popups.as_ref(),
            ),
        }
    }
}

impl<T: ButtonData + Clone> Widget<T> for ActionButton<T> {
    fn handle_event(&mut self, event: Event<'_>) -> Update<T> {
        if let Event::InspectLabel(hit) = event {
            if self.tooltip.rect.contains(hit.position()) {
                self.sync_help();
                if self.tooltip.text.is_empty() {
                    hit.offer(self.tooltip.rect, self.button.clipped_label());
                } else {
                    self.tooltip.measure(hit.fonts);
                }
            }
            return Update::none();
        }
        let mut update = self.button.handle_event(event.clone());
        update.needs_redraw |= self.sync_help();

        if matches!(event, Event::Focused(false) | Event::WindowFocused(false))
            || !self.button.is_enabled()
        {
            update.needs_redraw |= self.cancel_pending();
        }

        let pending = self
            .popup
            .as_ref()
            .is_some_and(|menu| menu.pending.is_some());

        if let Event::Frame { window, .. } = event
            && (pending || self.take_panel_return())
        {
            update.needs_redraw |= self.open_popup(
                window,
                ContextMenuTrigger::Focus(self.tooltip.rect.center()),
            );

            return update;
        }

        let activated = update.message.is_some();

        if activated {
            // An inline action can remove its own row immediately. Dismiss help
            // before reporting activation so no orphan tooltip outlives the
            // control, and do not rearm it until pointer entry happens again.
            update.needs_redraw |= self.tooltip.handle_event(Event::CursorLeft);
        }

        if self.popup.is_some() && update.message.take().is_some() {
            update.needs_redraw |= self.tooltip.close_tooltip();

            match event {
                Event::MouseInput {
                    position: Some(position),
                    window,
                    ..
                } => {
                    update.needs_redraw |=
                        self.open_popup(window, ContextMenuTrigger::Pointer(position));
                }
                Event::ContextMenu { window } => {
                    update.needs_redraw |= self.open_popup(
                        window,
                        ContextMenuTrigger::Focus(self.tooltip.rect.center()),
                    );
                }
                _ => self.defer_keyboard_open(),
            }
        } else if !activated {
            update.needs_redraw |= self.tooltip.handle_event(event);
        }

        update
    }

    fn append_accessibility(
        &self,
        builder: &mut AccessibilityBuilder,
        path: &mut Vec<usize>,
        nodes: &mut Vec<NodeId>,
    ) {
        builder.with_tooltip(
            nodes,
            (self.tooltip_text)(self.button.data()),
            |builder, nodes| {
                self.button.append_popup_accessibility(
                    builder,
                    path,
                    nodes,
                    self.popup_source().and_then(PopupSourceId::expanded),
                );
            },
        );
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> Update<T> {
        // UI Automation sends Expand/Collapse to popup openers. Expand can
        // arrive repeatedly before the frame that supplies its native owner.
        let mut update = match (request.action, self.popup_source()) {
            (Action::Expand | Action::Collapse, Some(_))
                if !path.is_empty() || !self.button.is_enabled() =>
            {
                return Update::none();
            }
            (Action::Expand, Some(source)) => {
                if source.expanded() == Some(true)
                    || self
                        .popup
                        .as_ref()
                        .is_some_and(|popup| popup.pending.is_some())
                {
                    return Update::none();
                }
                Update::redraw_with(self.data().clone())
            }
            (Action::Collapse, Some(source)) => {
                if source.expanded() == Some(true)
                    && let Err(error) = self.popups.request_popup_close(source)
                {
                    diagnostics::report(format_args!("Cannot close popup: {error}"));
                }
                let pending = self.cancel_pending();
                return Update::redraw_if(self.take_panel_return() || pending);
            }
            _ => self.button.handle_accessibility_action(path, request),
        };

        if update.message.is_some() {
            update.needs_redraw |= self.tooltip.handle_event(Event::CursorLeft);
        }

        if self.popup.is_some() && update.message.take().is_some() {
            self.button.focus_first();
            self.defer_keyboard_open();
        }

        if !self.button.has_focus() {
            update.needs_redraw |= self.cancel_pending();
        }

        update
    }

    fn has_focus(&self) -> bool {
        self.button.has_focus()
    }

    fn clear_focus(&mut self) -> bool {
        let changed = self.button.clear_focus();
        self.cancel_pending() || changed
    }

    fn focus_first(&mut self) -> bool {
        self.button.focus_first()
    }

    fn focus_last(&mut self) -> bool {
        self.button.focus_last()
    }

    fn frame_request(&self) -> FrameRequest {
        self.button
            .frame_request()
            .merge(self.tooltip.frame_request())
            // A theme change during the modal can replace the row. Wait for
            // layout before arming its deadline so a return never uses (0, 0)
            // or requests idle frames while there is no visible anchor.
            .merge(FrameRequest::deadline(
                self.panel_return().and_then(|request| request.0.get()),
            ))
            .merge(FrameRequest::deadline(
                self.popup.as_ref().and_then(|menu| menu.pending),
            ))
    }

    fn measure(&mut self, fonts: &FontContext, available_width: f32) -> GuiResult<Measure> {
        self.sync_style();
        self.sync_help();
        let measure = self.button.measure(fonts, available_width)?;
        self.tooltip.measure(fonts);
        Ok(measure)
    }

    fn layout(&mut self, fonts: &FontContext, rect: Rect) -> GuiResult<()> {
        self.sync_style();
        if let Some(PopupBinding {
            target: PopupTarget::Panel { anchor, .. },
            ..
        }) = &mut self.popup
        {
            anchor.layout(rect);
        }
        self.tooltip.set_rect(rect);
        self.button.layout(fonts, rect)
    }

    fn draw(&mut self, canvas: &Canvas, fonts: &FontContext, caret_visible: bool) -> GuiResult<()> {
        self.sync_style();
        self.button.draw(canvas, fonts, caret_visible)
    }

    fn focused_rect(&self) -> Option<Rect> {
        self.button.focused_rect()
    }

    fn cursor_icon(&self) -> CursorIcon {
        self.button.cursor_icon()
    }
}
