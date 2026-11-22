//! Localized help and assistive actions for text-field adornments.
//!
//! Editing, secret visibility and Tab order remain with the parent input. Geometry
//! comes from its retained layout; this module never guesses arrow positions or
//! creates native windows. Suggestion activation borrows the owner on one requested
//! Frame, and blur cancels that request. All state stays on the originating UI thread.

use crate::{
    AccessibilityBuilder, FontContext, FrameRequest,
    accessibility::{is_accessible_rect, rect_to_accesskit},
    graphics::{Point, Rect},
    text::editor::{TextInputSpinDirection, TextInputStatus},
    widgets::{
        Event, OverlayProducer, TooltipStyle, Update,
        controls::text_input::{
            TextInput, TextInputChrome, chrome::trailing_button::TrailingButtonKind,
        },
        overlays::tooltip::state::State as TooltipState,
    },
};
use accesskit::{Action as AccessibleAction, ActionRequest, Node, NodeId, Role};
use std::{slice, time::Instant};

/// Caller-localized action names, also used as hover help. No language or palette
/// is selected by the toolkit; the owning view refreshes these with its labels.
#[derive(Clone, Copy)]
pub struct TextInputActionLabels {
    pub increment: &'static str,
    pub decrement: &'static str,
    pub suggestions: &'static str,
}

// Zero remains the existing trailing button accessibility path.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Visibility = 0,
    Increment = 1,
    Decrement = 2,
    Suggestions = 3,
    /// The field's status mark: hover help for busy work and, through the
    /// retry trailing button over it, for failed work.
    Status = 4,
}

pub(crate) struct State {
    labels: Option<TextInputActionLabels>,
    help: TooltipState,
    target: Option<Action>,
    fonts: Option<FontContext>,
}

impl State {
    pub(crate) fn new(
        labels: Option<TextInputActionLabels>,
        style: TooltipStyle,
        popups: &OverlayProducer,
    ) -> Self {
        Self {
            labels,
            help: TooltipState::new("", style.for_icon(), popups),
            target: None,
            fonts: None,
        }
    }

    pub(crate) fn cancel(&mut self) -> bool {
        self.target = None;
        self.help.handle_event(Event::Focused(false))
    }

    fn label(&self, action: Action) -> Option<&str> {
        let labels = self.labels?;

        match action {
            Action::Increment => Some(labels.increment),
            Action::Decrement => Some(labels.decrement),
            Action::Suggestions => Some(labels.suggestions),
            Action::Visibility | Action::Status => None,
        }
    }

    pub(crate) fn frame_request(&self) -> FrameRequest {
        self.help.frame_request()
    }

    /// The hover help currently prepared for the pointer's target.
    #[cfg(test)]
    pub(crate) fn help_text(&self) -> &str {
        &self.help.text
    }
}

impl<T: TextInputChrome> TextInput<T> {
    fn inline_action_rect(&self, action: Action) -> Option<(Rect, bool)> {
        let layout = self.layouts.first();

        match action {
            Action::Visibility => self
                .trailing_button
                .as_ref()
                .filter(|toggle| matches!(toggle.kind, TrailingButtonKind::Visibility(_)))
                .map(|toggle| (toggle.rect, true)),
            Action::Status => layout?.status_rect().map(|rect| (rect, true)),
            Action::Suggestions => layout?.suggestion_button_rect().map(|rect| (rect, true)),
            Action::Increment | Action::Decrement => {
                let buttons = layout?.spin_button_layout()?;
                Some(if action == Action::Increment {
                    (buttons.increment_rect, buttons.increment_enabled)
                } else {
                    (buttons.decrement_rect, buttons.decrement_enabled)
                })
            }
        }
    }

    fn refresh_inline_help(&mut self, position: Point) {
        let target = [
            Action::Visibility,
            Action::Increment,
            Action::Decrement,
            Action::Status,
        ]
        .into_iter()
        .find_map(|action| {
            self.inline_action_rect(action)
                .filter(|(rect, _)| rect.contains(position))
                .map(|(rect, _)| (action, rect))
        });
        let Some(state) = &mut self.inline_actions else {
            return;
        };
        let next = target.map(|(action, _)| action);

        if state.target != next {
            state.help.handle_event(Event::CursorLeft);
            state.target = next;
        }

        let field = self.model.0.field.borrow();

        // Split the immutable reader from mutable help storage without copying
        // text each frame; the label comes from the field or fixed caller data.
        let label = match next {
            Some(Action::Visibility) => field
                .data
                .secret_visibility_label(field.input.is_secret_visible()),
            Some(Action::Increment) => state.labels.map(|labels| labels.increment),
            Some(Action::Decrement) => state.labels.map(|labels| labels.decrement),
            Some(Action::Status) => field.data.status(&field.input).map(|status| match status {
                TextInputStatus::Busy { description }
                | TextInputStatus::Failed { description, .. } => description,
            }),
            // A dropdown arrow is a standard affordance. Its localized name
            // belongs to accessibility, without an additional hover popup.
            Some(Action::Suggestions) | None => None,
        };

        state.help.set_text(label.unwrap_or(""));
        state
            .help
            .set_rect(target.map_or(Rect::new_empty(), |(_, rect)| rect));

        if let Some(fonts) = &state.fonts {
            state.help.measure(fonts);
        }
    }

    pub(crate) fn handle_inline_help(&mut self, event: Event<'_>) -> bool {
        if self.inline_actions.is_none() {
            return false;
        }

        self.refresh_inline_help(self.cursor_position);
        let state = self
            .inline_actions
            .as_mut()
            .expect("configured inline help remains present");

        match event {
            Event::Focused(false) | Event::WindowFocused(false) => state.cancel(),
            Event::MouseInput { .. }
            | Event::KeyboardInput(_)
            | Event::Edit { .. }
            | Event::ContextMenu { .. }
            | Event::Ime(_) => state.help.handle_event(Event::CursorLeft),
            _ => state.help.handle_event(event),
        }
    }

    pub(crate) fn layout_inline_help(&mut self, fonts: &FontContext) {
        if let Some(state) = &mut self.inline_actions {
            if state
                .fonts
                .as_ref()
                .is_none_or(|cached| !cached.shares_resources(fonts))
            {
                state.fonts = Some(fonts.clone());
            }

            self.refresh_inline_help(self.cursor_position);

            if let Some(state) = &mut self.inline_actions {
                state.help.handle_event(Event::PointerPosition {
                    position: self.cursor_position,
                });
            }
        }
    }

    pub(crate) fn append_inline_actions(
        &self,
        builder: &mut AccessibilityBuilder,
        path: &mut Vec<usize>,
        nodes: &mut Vec<NodeId>,
    ) {
        let Some(state) = &self.inline_actions else {
            return;
        };

        for action in [Action::Increment, Action::Decrement, Action::Suggestions] {
            let Some((rect, enabled)) = self.inline_action_rect(action) else {
                continue;
            };
            let Some(label) = state.label(action) else {
                continue;
            };

            if !is_accessible_rect(rect) {
                continue;
            }

            let mut node = Node::new(Role::Button);
            node.set_label(label);
            node.set_bounds(rect_to_accesskit(rect));

            if enabled {
                node.add_action(AccessibleAction::Click);
                node.add_action(AccessibleAction::Focus);
            } else {
                node.set_disabled();
            }

            path.push(action as usize);
            let id = builder.push_node(path, node, Vec::new());
            path.pop();
            nodes.push(id);
        }
    }

    pub(crate) fn apply_inline_action<Message>(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> Option<Update<Message>> {
        let action = match path {
            [index] if *index == Action::Increment as usize => Action::Increment,
            [index] if *index == Action::Decrement as usize => Action::Decrement,
            [index] if *index == Action::Suggestions as usize => Action::Suggestions,
            _ => return None,
        };

        let state = self.inline_actions.as_ref()?;
        state.label(action)?;
        let (_, enabled) = self.inline_action_rect(action)?;

        if !enabled {
            return Some(Update::none());
        }

        if !matches!(
            request.action,
            AccessibleAction::Click | AccessibleAction::Focus
        ) {
            return Some(Update::none());
        }

        let changed = self.model.with_field_mut(|field| {
            let was_focused = self.controller.focused_field().is_some();
            self.controller
                .set_focused_field(slice::from_mut(field), Some(0));
            !was_focused
        });

        if request.action == AccessibleAction::Focus {
            return Some(Update::redraw_if(changed));
        }

        let action_changed = match action {
            Action::Increment | Action::Decrement => self.model.with_field_mut(|field| {
                let direction = if action == Action::Increment {
                    TextInputSpinDirection::Increment
                } else {
                    TextInputSpinDirection::Decrement
                };
                field.data.apply_spin(&mut field.input, direction)
            }),
            Action::Suggestions => {
                self.pending_suggestions.get_or_insert_with(Instant::now);
                true
            }
            Action::Visibility | Action::Status => false,
        };

        if let Some(state) = &mut self.inline_actions {
            state.help.handle_event(Event::CursorLeft);
        }

        Some(Update::redraw_if(changed || action_changed))
    }
}

#[cfg(test)]
mod tests {
    //! Actual field layouts and accessible actions without a display or native
    //! owner. Caller strings deliberately differ from the toolkit's action names.

    use crate::{
        PopupCommandQueue,
        appearance::theme::{Appearance, FONT_SIZE_CONTROL},
        graphics::{surfaces, text::FontMgr},
        text::editor::{
            TextInput as Model, TextInputCaption, TextInputSpinButtons, TextInputStyle,
            TextInputSuggestion,
        },
        widgets::{RenderState, TextInputHandle, Widget, controls::text_input::chrome::actions::*},
    };

    use accesskit::TreeId;

    struct Chrome {
        numeric: bool,
    }

    impl TextInputChrome for Chrome {
        fn caption(&self) -> TextInputCaption<'_> {
            TextInputCaption::Label("fixture.field")
        }

        fn style(&self, _: &Model) -> TextInputStyle {
            Appearance::Dark.text_input_style(FONT_SIZE_CONTROL)
        }

        fn secret_visibility_label(&self, visible: bool) -> Option<&str> {
            Some(if visible {
                "fixture.hide"
            } else {
                "fixture.show"
            })
        }

        fn spin_buttons(&self, input: &Model) -> Option<TextInputSpinButtons> {
            self.numeric.then(|| TextInputSpinButtons {
                increment_enabled: true,
                decrement_enabled: input.text() != "0",
            })
        }

        fn apply_spin(&self, input: &mut Model, direction: TextInputSpinDirection) -> bool {
            let value: u64 = input.text().parse().unwrap();

            let value = match direction {
                TextInputSpinDirection::Increment => value.checked_add(1),
                TextInputSpinDirection::Decrement => value.checked_sub(1),
            };

            if let Some(value) = value {
                input.set_selection(0, input.text().len());
                input.replace_selection(&value.to_string());
                true
            } else {
                false
            }
        }

        fn suggestions(&self, _: &Model) -> Option<Vec<TextInputSuggestion>> {
            (!self.numeric).then(|| {
                vec![TextInputSuggestion {
                    value: "fixture.choice".into(),
                    tooltip: None,
                }]
            })
        }
    }

    #[track_caller]
    fn draw(input: &mut TextInput<Chrome>, fonts: &FontContext) {
        let mut surface = surfaces::raster_n32_premul((340, 100)).unwrap();
        <TextInput<Chrome> as Widget<()>>::layout(
            input,
            fonts,
            Rect::from_xywh(10.0, 10.0, 300.0, 80.0),
        )
        .unwrap();
        <TextInput<Chrome> as Widget<()>>::draw(input, surface.canvas(), fonts, false).unwrap();
    }

    fn labels() -> TextInputActionLabels {
        TextInputActionLabels {
            increment: "fixture.more",
            decrement: "fixture.less",
            suggestions: "fixture.choices",
        }
    }

    #[track_caller]
    fn click(input: &mut TextInput<Chrome>, path: usize) -> Update<()> {
        input.handle_accessibility_action(
            &[path],
            &ActionRequest {
                action: AccessibleAction::Click,
                target_tree: TreeId::ROOT,
                target_node: NodeId(0),
                data: None,
            },
        )
    }

    #[test]
    fn named_numeric_actions_obey_disabled_state_without_adding_tab_stops() {
        let fonts = FontContext::new(FontMgr::new());
        let commands = PopupCommandQueue::new();
        let model = TextInputHandle::new(Chrome { numeric: true }, "0".into(), false);
        let mut input = TextInput::with_overlays(model.clone(), &commands.producer())
            .with_action_tooltips(labels(), Appearance::Dark.tooltip_style());
        draw(&mut input, &fonts);
        let mut builder = AccessibilityBuilder::new("fixture", input.rect);
        let mut nodes = Vec::new();
        <TextInput<Chrome> as Widget<()>>::append_accessibility(
            &input,
            &mut builder,
            &mut Vec::new(),
            &mut nodes,
        );

        let (tree, _) = builder.finish(nodes).into_parts();

        for (label, enabled) in [(labels().increment, true), (labels().decrement, false)] {
            let (_, node) = tree
                .nodes
                .iter()
                .find(|(_, node)| node.label() == Some(label))
                .unwrap();
            assert_eq!(node.supports_action(AccessibleAction::Click), enabled);
        }

        assert!(!click(&mut input, 2).needs_redraw);
        assert_eq!(model.text(), "0");
        assert!(click(&mut input, 1).needs_redraw);
        assert_eq!(model.text(), "1");
        draw(&mut input, &fonts);
        assert!(click(&mut input, 2).needs_redraw);
        assert_eq!(model.text(), "0");
        assert!(!<TextInput<Chrome> as Widget<()>>::advance_focus_within(
            &mut input, false
        ));

        assert_eq!(
            <TextInput<Chrome> as Widget<()>>::frame_request(&input),
            FrameRequest::default()
        );
    }

    #[test]
    fn suggestion_activation_schedules_one_owner_frame_and_blur_cancels_it() {
        let fonts = FontContext::new(FontMgr::new());
        let commands = PopupCommandQueue::new();
        let model = TextInputHandle::new(Chrome { numeric: false }, "".into(), false);
        let mut input = TextInput::with_overlays(model, &commands.producer())
            .with_action_tooltips(labels(), Appearance::Dark.tooltip_style());
        draw(&mut input, &fonts);
        assert!(click(&mut input, 3).needs_redraw);
        let frame = <TextInput<Chrome> as Widget<()>>::frame_request(&input);

        assert!(
            !frame.animation
                && frame
                    .deadline
                    .is_some_and(|deadline| deadline <= Instant::now())
        );

        assert!(commands.drain().is_empty());
        let _: Update<()> = input.handle_event(Event::Focused(false));

        assert_eq!(
            <TextInput<Chrome> as Widget<()>>::frame_request(&input),
            FrameRequest::default()
        );
    }

    #[test]
    fn suggestion_arrow_keeps_its_accessible_name_without_hover_help() {
        let fonts = FontContext::new(FontMgr::new());
        let commands = PopupCommandQueue::new();
        let model = TextInputHandle::new(Chrome { numeric: false }, String::new(), false);
        let mut input = TextInput::with_overlays(model, &commands.producer())
            .with_action_tooltips(labels(), Appearance::Dark.tooltip_style());
        draw(&mut input, &fonts);
        let position = input
            .inline_action_rect(Action::Suggestions)
            .unwrap()
            .0
            .center();
        let _: Update<()> = input.handle_event(Event::PointerPosition { position });
        // Pointer refresh after a redraw must not rearm a hover popup either.
        draw(&mut input, &fonts);
        let help = &input.inline_actions.as_ref().unwrap().help;
        assert!(help.text.is_empty() && !help.hovered && !help.popup_visible);

        assert_eq!(
            <TextInput<Chrome> as Widget<()>>::frame_request(&input),
            FrameRequest::default()
        );

        assert!(commands.drain().is_empty());

        let mut builder = AccessibilityBuilder::new("fixture", input.rect);
        let mut nodes = Vec::new();
        <TextInput<Chrome> as Widget<()>>::append_accessibility(
            &input,
            &mut builder,
            &mut Vec::new(),
            &mut nodes,
        );

        let (tree, _) = builder.finish(nodes).into_parts();
        let (_, arrow) = tree
            .nodes
            .iter()
            .find(|(_, node)| node.label() == Some(labels().suggestions))
            .unwrap();
        assert!(arrow.supports_action(AccessibleAction::Click));
        assert!(click(&mut input, Action::Suggestions as usize).needs_redraw);
        assert!(input.pending_suggestions.is_some());
    }

    #[test]
    fn inline_help_uses_real_arrow_bounds_and_live_secret_action_text() {
        let fonts = FontContext::new(FontMgr::new());
        let commands = PopupCommandQueue::new();
        let model = TextInputHandle::new(Chrome { numeric: true }, "0".into(), false);
        let mut input = TextInput::with_overlays(model, &commands.producer())
            .with_action_tooltips(labels(), Appearance::Dark.tooltip_style());
        draw(&mut input, &fonts);
        let position = input
            .inline_action_rect(Action::Increment)
            .unwrap()
            .0
            .center();
        let before = Instant::now();
        let _: Update<()> = input.handle_event(Event::PointerPosition { position });

        assert_eq!(
            input.inline_actions.as_ref().unwrap().help.text,
            labels().increment
        );

        let deadline = <TextInput<Chrome> as Widget<()>>::frame_request(&input)
            .deadline
            .unwrap();
        assert!(deadline >= before && deadline <= Instant::now());
        let update: Update<()> = input.handle_event(Event::PointerPosition { position });
        assert!(!update.needs_redraw);

        assert_eq!(
            <TextInput<Chrome> as Widget<()>>::frame_request(&input).deadline,
            Some(deadline)
        );

        let model = TextInputHandle::new(Chrome { numeric: false }, "fixture.secret".into(), false);
        model.with_field_mut(|field| field.input.set_secret(true));
        let mut input = TextInput::with_overlays(model, &commands.producer())
            .with_secret_tooltip(Appearance::Dark.tooltip_style());
        draw(&mut input, &fonts);
        let position = input.trailing_button.as_ref().unwrap().rect.center();
        let _: Update<()> = input.handle_event(Event::PointerPosition { position });

        assert_eq!(
            input.inline_actions.as_ref().unwrap().help.text,
            "fixture.show"
        );

        click(&mut input, 0);
        draw(&mut input, &fonts);

        assert_eq!(
            input.inline_actions.as_ref().unwrap().help.text,
            "fixture.hide"
        );
    }

    #[test]
    fn stationary_eye_tooltip_survives_repeated_owner_frames() {
        // A tall field with an internal label distinguishes provisional button
        // bounds from the final bounds aligned to its shaped editing row.
        const SIZE: (i32, i32) = (340, 100);
        let (width, height) = (SIZE.0 as f32, SIZE.1 as f32);
        let fonts = FontContext::new(FontMgr::new());
        let commands = PopupCommandQueue::new();
        let model = TextInputHandle::new(Chrome { numeric: false }, "fixture.secret".into(), false);
        model.with_field_mut(|field| field.input.set_secret(true));
        let mut input = TextInput::with_overlays(model, &commands.producer())
            .with_secret_tooltip(Appearance::Dark.tooltip_style());
        let mut surface = surfaces::raster_n32_premul(SIZE).unwrap();
        <TextInput<Chrome> as Widget<()>>::render(
            &mut input,
            surface.canvas(),
            &fonts,
            width,
            height,
            RenderState::default(),
        )
        .unwrap();
        let position = input.trailing_button.as_ref().unwrap().rect.center();

        let state = RenderState {
            pointer_position: Some(position),
            ..RenderState::default()
        };

        <TextInput<Chrome> as Widget<()>>::render(
            &mut input,
            surface.canvas(),
            &fonts,
            width,
            height,
            state,
        )
        .unwrap();
        let help = &mut input.inline_actions.as_mut().unwrap().help;
        assert!(help.hovered);
        assert!(!help.text.is_empty());
        let rect = help.rect;
        let hover_started_at = help.hover_started_at;
        // Emulate a successfully published popup without opening a native window.
        // Owner repainting must not withdraw it before its own first frame paints.
        help.popup_visible = true;

        for _ in 0..3 {
            <TextInput<Chrome> as Widget<()>>::render(
                &mut input,
                surface.canvas(),
                &fonts,
                width,
                height,
                state,
            )
            .unwrap();
            let help = &input.inline_actions.as_ref().unwrap().help;
            let pending = commands.drain();

            assert!(
                help.popup_visible,
                "an unchanged owner frame must retain its tooltip"
            );

            assert!(pending.is_empty(), "repainting must not close the tooltip");
            assert_eq!(help.rect, rect);
            assert_eq!(help.hover_started_at, hover_started_at);
        }

        // A genuine geometry change must still retire the old popup even if the
        // stationary cursor remains inside the button at its new position.
        let moved = Rect::from_xywh(0.0, 1.0, width, height);
        <TextInput<Chrome> as Widget<()>>::layout(&mut input, &fonts, moved).unwrap();
        let _: Update<()> = input.handle_event(Event::PointerPosition { position });
        assert!(!input.inline_actions.as_ref().unwrap().help.popup_visible);
        assert_eq!(commands.drain().len(), 1);
    }
}
