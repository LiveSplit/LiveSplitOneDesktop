//! Local hotkey recording/clearing controls and their shared selection handles.
//!
//! This module does not register global hotkeys or apply settings. Embedding
//! windows read selections and supply display resolution, fonts and messages;
//! keep handle access and event dispatch on the UI thread.
//! The supplied appearance reader preserves live colors without retaining the
//! window or publishing preferences. Recording and selection share only the handle.

use crate::{
    localization::Label,
    timer::hotkeys::{HotkeyDisplayResolver, hotkey_from_key_event},
    ui::{editor_controls::compact_remove_button, settings_table::tr},
};
use livesplit_core::{
    Lang,
    hotkey::{Hotkey, display::Binding},
};
use livesplit_gui::{
    AccessibilityBuilder, FontContext, FrameRequest, GuiResult, PopupCommandProducer,
    accesskit::{Action, ActionRequest, NodeId},
    graphics::{Canvas, Color, Paint, Rect, paint},
    input::{CursorIcon, ElementState, Key, KeyEvent, ModifiersState, PhysicalKey},
    theme::{AppearanceHandle, COMPACT_ICON_SIZE, FONT_SIZE_MENU},
    widgets::{
        ActionButton, Button, ButtonData, ButtonProps, ButtonStyle, Event, Measure, Update, Widget,
        draw_button, measure_button,
    },
};
use std::{cell::RefCell, mem, rc::Rc};

#[derive(Clone)]
pub struct HotkeyButtonHandle(Rc<RefCell<HotkeyButtonState>>);

impl HotkeyButtonHandle {
    pub fn new(value: Option<Hotkey>, resolver: Option<HotkeyDisplayResolver>) -> Self {
        Self(Rc::new(RefCell::new(HotkeyButtonState {
            value,
            recording: Recording::Idle,
            resolver,
        })))
    }

    /// Change display lookup without replacing the recorded value or recording
    /// state. Release the old resolver after the borrow: its last owner may stop
    /// a native hook worker, which must not run inside a control-state borrow.
    pub fn set_display_resolver(&self, resolver: Option<HotkeyDisplayResolver>) {
        let previous = {
            let mut state = self.0.borrow_mut();
            mem::replace(&mut state.resolver, resolver)
        };

        drop(previous);
    }

    pub fn value(&self) -> Option<Hotkey> {
        self.0.borrow().value
    }

    pub fn set_value(&self, value: Option<Hotkey>) -> bool {
        let mut state = self.0.borrow_mut();

        if state.value == value {
            return false;
        }

        state.value = value;
        true
    }

    pub fn recording(&self) -> bool {
        self.0.borrow().recording != Recording::Idle
    }

    pub fn set_recording(&self, recording: bool) -> bool {
        let mut state = self.0.borrow_mut();
        if (state.recording != Recording::Idle) == recording {
            return false;
        }
        state.recording = if recording {
            Recording::Waiting
        } else {
            Recording::Idle
        };
        true
    }

    /// Consume input before a container can interpret Tab as navigation.
    /// A modifier can be a binding on its own or the beginning of a chord.
    /// Wait for the last recorded key's release so both remain possible and
    /// the release of the Enter/Space that armed the recorder is harmless.
    pub fn record_key(&self, event: &KeyEvent, modifiers: ModifiersState) -> Option<bool> {
        let mut state = self.0.borrow_mut();
        if state.recording == Recording::Idle {
            return None;
        }

        if let Some(key) = hotkey_from_key_event(event, modifiers) {
            let changed = state.value != Some(key);
            state.value = Some(key);
            state.recording = Recording::Pressed(event.physical_key);
            return Some(changed);
        }

        if event.state == ElementState::Released
            && state.recording == Recording::Pressed(event.physical_key)
        {
            state.recording = Recording::Idle;
            return Some(true);
        }
        Some(false)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Recording {
    Idle,
    Waiting,
    Pressed(PhysicalKey),
}

struct HotkeyButtonState {
    value: Option<Hotkey>,
    recording: Recording,
    resolver: Option<HotkeyDisplayResolver>,
}

#[derive(Clone)]
struct Recorder {
    handle: HotkeyButtonHandle,
    label: Rc<str>,
    lang: Lang,
    appearance: AppearanceHandle,
}

impl ButtonData for Recorder {
    fn label(&self) -> &str {
        &self.label
    }

    fn accessibility_description(&self) -> Option<&str> {
        Some(tr(Label::HotkeyButtonTooltip, self.lang))
    }

    fn accessibility_value(&self) -> Option<String> {
        let binding = self.button_label();
        Some(if binding.is_empty() {
            tr(Label::NotSpecified, self.lang).to_owned()
        } else {
            binding
        })
    }

    fn toggled(&self) -> Option<bool> {
        Some(self.handle.recording())
    }
}

impl Recorder {
    // Diameter in logical pixels of the recording indicator for an unbound key.
    const RECORDING_DOT_DIAMETER: f32 = 14.0;
    const RECORDING_COLOR: Color = Color::from_rgb(255, 0, 0);

    fn button_label(&self) -> String {
        let state = self.handle.0.borrow();

        let Some(hotkey) = state.value else {
            return String::new();
        };

        // The row supplies its resolved preview language. The same core display
        // path handles native lookup and hook-free fallback; saved identifiers
        // are never reused as UI labels or reconstructed from localized text.
        state
            .resolver
            .as_ref()
            .map_or_else(
                || Binding::new(hotkey, self.lang),
                |resolver| resolver.resolve(hotkey, self.lang),
            )
            .to_string()
    }

    fn shows_recording_dot(&self) -> bool {
        let state = self.handle.0.borrow();
        state.value.is_none() && state.recording != Recording::Idle
    }

    fn button_style(&self) -> ButtonStyle {
        // Measurement and painting already observe the live button palette.
        // Retaining a reader preserves that boundary without rebuilding rows.
        let appearance = self.appearance.get();
        let mut style = appearance.dialog_button_style();
        style.min_width = 132.0;
        style.min_height = 22.0;
        style.font_size = appearance.text_scale().apply(FONT_SIZE_MENU);
        style.padding_y = 0.0;

        if self.handle.recording() && !appearance.has_high_contrast() {
            style.colors.text = Self::RECORDING_COLOR;
            style.colors.hover_text = Self::RECORDING_COLOR;
            style.colors.pressed_text = Self::RECORDING_COLOR;
        }

        style
    }
}

pub struct HotkeyButtonWidget {
    button: Button<Recorder>,
    modifiers: ModifiersState,
}

impl HotkeyButtonWidget {
    pub fn new(
        label: &str,
        handle: HotkeyButtonHandle,
        appearance: AppearanceHandle,
        lang: Lang,
    ) -> Self {
        let recorder = Recorder {
            label: label.into(),
            handle,
            appearance,
            lang,
        };
        let style = recorder.button_style();
        let button = Button::with_style(recorder, style).with_painted_face(
            |recorder, canvas, fonts, props| {
                let label = recorder.button_label();
                let style = recorder.button_style();
                let layout = draw_button(
                    canvas,
                    fonts,
                    &style,
                    ButtonProps {
                        label: &label,
                        ..props
                    },
                );
                if recorder.shows_recording_dot() {
                    draw_recording_dot(
                        canvas,
                        props.rect,
                        props.state.text_color(&style.colors, true),
                    );
                }
                Ok(layout.label_clipped.then(|| Rc::from(label)))
            },
        );
        Self {
            button,
            modifiers: ModifiersState::default(),
        }
    }

    fn apply<Message>(&mut self, update: Update<Recorder>) -> Update<Message> {
        let mut changed = update.needs_redraw;
        if let Some(recorder) = &update.message {
            changed |= recorder.handle.set_recording(!recorder.handle.recording());
        }
        Update {
            needs_redraw: changed,
            ..update.replace_message(None)
        }
    }
}

impl<Message> Widget<Message> for HotkeyButtonWidget {
    fn handle_event(&mut self, event: Event<'_>) -> Update<Message> {
        match &event {
            Event::ModifiersChanged(modifiers) => self.modifiers = *modifiers,
            Event::KeyboardInput(key) => {
                if let Some(changed) = self.button.data().handle.record_key(key, self.modifiers) {
                    return Update::redraw_if(changed).handled_key();
                }
                if key.repeat {
                    return Update {
                        key_handled: self.button.has_focus()
                            && matches!(key.logical_key.as_ref(), Key::Character(" ")),
                        ..Update::none()
                    };
                }
            }
            _ => {}
        }

        let lost_window_focus =
            matches!(event, Event::Focused(false) | Event::WindowFocused(false));
        let was_focused = self.button.has_focus();
        let mut update = self.button.handle_event(event);
        if lost_window_focus || (was_focused && !self.button.has_focus()) {
            update.needs_redraw |= self.button.data().handle.set_recording(false);
        }
        self.apply(update)
    }

    fn append_accessibility(
        &self,
        builder: &mut AccessibilityBuilder,
        path: &mut Vec<usize>,
        nodes: &mut Vec<NodeId>,
    ) {
        self.button.append_accessibility(builder, path, nodes);
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> Update<Message> {
        let mut update = self.button.handle_accessibility_action(path, request);
        // A client can toggle directly without first sending a Focus action.
        // Captured keyboard events must now belong to this row.
        if update.message.is_some() {
            update.needs_redraw |= self.button.focus_first();
        } else if path.is_empty() && request.action == Action::Blur {
            update.needs_redraw |= self.button.data().handle.set_recording(false);
        }
        self.apply(update)
    }

    fn has_focus(&self) -> bool {
        self.button.has_focus()
    }

    fn clear_focus(&mut self) -> bool {
        let changed = self.button.clear_focus();
        self.button.data().handle.set_recording(false) || changed
    }

    fn focus_first(&mut self) -> bool {
        self.button.focus_first()
    }

    fn focused_rect(&self) -> Option<Rect> {
        self.button.focused_rect()
    }

    fn measure(&mut self, fonts: &FontContext, _available_width: f32) -> GuiResult<Measure> {
        // A generic painted button fills its allocation. This row still sizes
        // itself to the localized shortcut under the live appearance.
        let recorder = self.button.data();
        Ok(measure_button(
            fonts,
            &recorder.button_style(),
            &recorder.button_label(),
        ))
    }

    fn layout(&mut self, fonts: &FontContext, rect: Rect) -> GuiResult<()> {
        self.button.layout(fonts, rect)
    }

    fn draw(&mut self, canvas: &Canvas, fonts: &FontContext, caret_visible: bool) -> GuiResult<()> {
        self.button.draw(canvas, fonts, caret_visible)
    }

    fn cursor_icon(&self) -> CursorIcon {
        self.button.cursor_icon()
    }
}

// A label is supplied by row assembly, alongside the originating popup producer.
// The clear action stays local to its retained hotkey model; it sends no window
// command and cannot register or unregister a global hotkey itself.
#[derive(Clone)]
struct ClearHotkey {
    label: &'static str,
    action_name: Rc<str>,
}

impl ButtonData for ClearHotkey {
    fn label(&self) -> &str {
        self.label
    }

    fn accessibility_description(&self) -> Option<&str> {
        Some(&self.action_name)
    }
}

pub struct HotkeyClearWidget {
    handle: HotkeyButtonHandle,
    button: ActionButton<ClearHotkey>,
}

impl HotkeyClearWidget {
    // Logical target/glyph width. Its outline uses the existing row gutter, and
    // the same fixed slot remains reserved even when there is no key to clear.
    const CLEAR_WIDTH: f32 = COMPACT_ICON_SIZE;

    pub fn new(
        handle: HotkeyButtonHandle,
        appearance: AppearanceHandle,
        label: &'static str,
        action_name: &str,
        popups: &PopupCommandProducer,
    ) -> Self {
        Self {
            handle,
            button: compact_remove_button(
                ClearHotkey {
                    label,
                    action_name: action_name.into(),
                },
                appearance,
                Self::CLEAR_WIDTH,
                popups,
            ),
        }
    }

    fn visible(&self) -> bool {
        self.handle.value().is_some()
    }

    fn apply<Message>(&mut self, update: Update<ClearHotkey>) -> Update<Message> {
        let mut changed = update.needs_redraw;

        if update.message.is_some() {
            changed |= self.handle.set_value(None);
            changed |= self.handle.set_recording(false);
            changed |= self.button.handle_event(Event::Focused(false)).needs_redraw;
        }

        Update {
            needs_redraw: changed,
            ..update.replace_message(None)
        }
    }
}

impl<Message> Widget<Message> for HotkeyClearWidget {
    fn handle_event(&mut self, event: Event<'_>) -> Update<Message> {
        let update = self.button.handle_event(if self.visible() {
            event
        } else {
            Event::Focused(false)
        });
        self.apply(update)
    }

    fn append_accessibility(
        &self,
        builder: &mut AccessibilityBuilder,
        path: &mut Vec<usize>,
        nodes: &mut Vec<NodeId>,
    ) {
        if self.visible() {
            self.button.append_accessibility(builder, path, nodes);
        }
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> Update<Message> {
        if !self.visible() {
            return Update::none();
        }

        let update = self.button.handle_accessibility_action(path, request);
        self.apply(update)
    }

    fn has_focus(&self) -> bool {
        self.visible() && self.button.has_focus()
    }

    fn clear_focus(&mut self) -> bool {
        self.button.clear_focus()
    }

    fn focus_first(&mut self) -> bool {
        self.visible() && self.button.focus_first()
    }

    fn focus_last(&mut self) -> bool {
        self.visible() && self.button.focus_last()
    }

    fn frame_request(&self) -> FrameRequest {
        if self.visible() {
            self.button.frame_request()
        } else {
            FrameRequest::default()
        }
    }

    fn measure(&mut self, fonts: &FontContext, width: f32) -> GuiResult<Measure> {
        self.button.measure(fonts, width)
    }

    fn layout(&mut self, fonts: &FontContext, rect: Rect) -> GuiResult<()> {
        self.button.layout(fonts, rect)
    }

    fn draw(&mut self, canvas: &Canvas, fonts: &FontContext, caret_visible: bool) -> GuiResult<()> {
        if self.visible() {
            self.button.draw(canvas, fonts, caret_visible)?;
        }

        Ok(())
    }

    fn focused_rect(&self) -> Option<Rect> {
        self.visible().then(|| self.button.focused_rect()).flatten()
    }

    fn cursor_icon(&self) -> CursorIcon {
        if self.visible() {
            self.button.cursor_icon()
        } else {
            CursorIcon::Default
        }
    }
}

fn draw_recording_dot(canvas: &Canvas, rect: Rect, color: Color) {
    let mut paint = Paint::default();
    paint.set_anti_alias(true);
    paint.set_color(color);
    paint.set_style(paint::Style::Fill);

    canvas.draw_circle(
        (rect.center_x(), rect.center_y()),
        Recorder::RECORDING_DOT_DIAMETER * 0.5,
        &paint,
    );
}

#[cfg(test)]
mod tests {
    //! Real retained hotkey values with shared control routing; no hotkey
    //! registration, native window or preference publisher is involved.

    use crate::{
        localization::{Label, SUPPORTED_LANGUAGES, resolve},
        timer::hotkeys::HotkeyDisplayResolver,
        ui::settings_table::controls::hotkey_button::*,
    };
    use livesplit_core::SharedTimer;
    use livesplit_gui::{
        AccessibilityBuilder, ClickSettings, FontContext, PopupCommandQueue, Window,
        accesskit::{Action, ActionRequest, Role, TreeId},
        graphics::{Point, Rect, text::FontMgr},
        input::MouseButton,
        theme::{Appearance, LiveAppearance},
        widgets::{Update, Widget},
    };

    #[test]
    fn hotkey_recording_starts_only_after_a_completed_click() {
        let fonts = FontContext::new(FontMgr::new());
        let window = Window::for_widget_test();
        let appearance = LiveAppearance::new(Appearance::Dark);
        let handle = HotkeyButtonHandle::new(None, None);
        let mut button = HotkeyButtonWidget::new(
            "fixture.action",
            handle.clone(),
            appearance.reader(),
            SUPPORTED_LANGUAGES[0],
        );
        let bounds = Rect::from_wh(160.0, 40.0);
        Widget::<()>::layout(&mut button, &fonts, bounds).unwrap();
        let center = bounds.center();
        let outside = Point::new(bounds.right + bounds.width(), center.y);
        let input = |state, position| Event::MouseInput {
            state,
            button: MouseButton::Left,
            position: Some(position),
            window: &window,
            click_settings: ClickSettings::SINGLE,
        };

        for (release, recording) in [(outside, false), (center, true)] {
            Widget::<()>::handle_event(&mut button, input(ElementState::Pressed, center));
            assert!(!handle.recording());
            Widget::<()>::handle_event(&mut button, input(ElementState::Released, release));
            assert_eq!(handle.recording(), recording);
        }
    }

    #[test]
    fn localized_labels_preserve_recorded_values_with_and_without_a_resolver() {
        let binding = "Ctrl + Shift + Numpad1".parse().unwrap();
        let changed = "Alt + NumpadEnter".parse().unwrap();
        let resolver = HotkeyDisplayResolver::new::<SharedTimer>(None);

        for &lang in SUPPORTED_LANGUAGES {
            for appearance in [Appearance::Dark, Appearance::Light] {
                let appearance = LiveAppearance::new(appearance);

                for resolver in [None, Some(resolver.clone())] {
                    let handle = HotkeyButtonHandle::new(Some(binding), resolver);
                    let button = HotkeyButtonWidget::new(
                        "fixture.action",
                        handle.clone(),
                        appearance.reader(),
                        lang,
                    );

                    assert_eq!(
                        button.button.data().button_label(),
                        Binding::new(binding, lang).to_string()
                    );

                    assert_eq!(handle.value(), Some(binding));

                    assert_eq!(
                        handle.value().unwrap().to_string(),
                        "Ctrl + Shift + Numpad1"
                    );

                    handle.set_recording(true);
                    handle.set_value(Some(changed));

                    assert_eq!(
                        button.button.data().button_label(),
                        Binding::new(changed, lang).to_string()
                    );

                    assert!(handle.recording());
                    assert_eq!(handle.value(), Some(changed));

                    handle.set_value(None);
                    assert!(button.button.data().button_label().is_empty());
                    assert!(button.button.data().shows_recording_dot());
                    handle.set_recording(false);
                    assert!(button.button.data().button_label().is_empty());
                    assert!(!button.button.data().shows_recording_dot());
                }
            }
        }
    }

    #[test]
    fn localized_clear_actions_are_accessible_and_hidden_empty_slots_cannot_act() {
        let fonts = FontContext::new(FontMgr::new());
        let commands = PopupCommandQueue::new();
        let appearance = LiveAppearance::new(Appearance::Dark);
        let bounds = Rect::from_wh(20.0, 20.0);

        for &lang in SUPPORTED_LANGUAGES {
            let handle = HotkeyButtonHandle::new(Some("F1".parse().unwrap()), None);
            handle.set_recording(true);
            let label = resolve(Label::ClearHotkey, lang);

            let mut clear = HotkeyClearWidget::new(
                handle.clone(),
                appearance.reader(),
                label,
                "fixture.action",
                &commands.producer(),
            );

            <HotkeyClearWidget as Widget<()>>::layout(&mut clear, &fonts, bounds).unwrap();
            let mut builder = AccessibilityBuilder::new("fixture", bounds);
            let mut children = Vec::new();
            <HotkeyClearWidget as Widget<()>>::append_accessibility(
                &clear,
                &mut builder,
                &mut Vec::new(),
                &mut children,
            );

            let (tree, _) = builder.finish(children).into_parts();
            let (id, node) = tree
                .nodes
                .iter()
                .find(|(_, node)| node.role() == Role::Button)
                .unwrap();
            assert_eq!(node.label(), Some(label));
            assert!(node.supports_action(Action::Click));
            assert!(<HotkeyClearWidget as Widget<()>>::focus_first(&mut clear));

            let update: Update<()> = clear.handle_accessibility_action(
                &[],
                &ActionRequest {
                    action: Action::Click,
                    target_tree: TreeId::ROOT,
                    target_node: *id,
                    data: None,
                },
            );

            assert!(update.needs_redraw && update.message.is_none());
            assert!(handle.value().is_none() && !handle.recording());
            assert!(!<HotkeyClearWidget as Widget<()>>::has_focus(&clear));
            assert!(!<HotkeyClearWidget as Widget<()>>::focus_first(&mut clear));

            assert_eq!(
                <HotkeyClearWidget as Widget<()>>::frame_request(&clear),
                FrameRequest::default()
            );

            let mut builder = AccessibilityBuilder::new("fixture", bounds);
            let mut children = Vec::new();
            <HotkeyClearWidget as Widget<()>>::append_accessibility(
                &clear,
                &mut builder,
                &mut Vec::new(),
                &mut children,
            );

            assert!(children.is_empty());
        }
    }
}
