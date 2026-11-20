//! Local hotkey recording/clearing controls and their shared selection handles.
//!
//! This module does not register global hotkeys or apply settings. Embedding
//! windows read selections and supply display resolution, fonts and messages;
//! keep handle access and event dispatch on the UI thread.
//! The supplied appearance reader preserves live colors without retaining the
//! window or publishing preferences. Recording and selection share only the handle.

use crate::windows::{editor_common::compact_remove_button, settings_table::*};
use livesplit_core::hotkey::display::Binding;
use livesplit_gui::{
    FrameRequest, PopupCommandProducer,
    accesskit::NodeId,
    graphics::paint,
    theme::COMPACT_ICON_SIZE,
    widgets::{ActionButton, ButtonData, ButtonStyle},
};
use std::{cell::RefCell, mem, rc::Rc};

#[derive(Clone)]
pub struct HotkeyButtonHandle(Rc<RefCell<HotkeyButtonState>>);

impl HotkeyButtonHandle {
    pub fn new(value: Option<Hotkey>, resolver: Option<HotkeyDisplayResolver>) -> Self {
        Self(Rc::new(RefCell::new(HotkeyButtonState {
            value,
            recording: false,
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
        self.0.borrow().recording
    }

    pub fn set_recording(&self, recording: bool) -> bool {
        let mut state = self.0.borrow_mut();

        if state.recording == recording {
            return false;
        }

        state.recording = recording;
        true
    }
}

struct HotkeyButtonState {
    value: Option<Hotkey>,
    recording: bool,
    resolver: Option<HotkeyDisplayResolver>,
}

pub struct HotkeyButtonWidget {
    handle: HotkeyButtonHandle,
    rect: Rect,
    cursor_position: Point,
    modifiers: ModifiersState,
    appearance: AppearanceHandle,
    lang: Lang,
    clipped_label: Option<String>,
}

impl HotkeyButtonWidget {
    const RECORDING_DOT_DIAMETER: f32 = 14.0;
    const RECORDING_COLOR: Color = Color::from_rgb(255, 0, 0);

    pub fn new(handle: HotkeyButtonHandle, appearance: AppearanceHandle, lang: Lang) -> Self {
        Self {
            handle,
            rect: Rect::new_empty(),
            cursor_position: Point::new(0.0, 0.0),
            modifiers: ModifiersState::default(),
            appearance,
            lang,
            clipped_label: None,
        }
    }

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
        state.value.is_none() && state.recording
    }

    fn contains(&self, point: Point) -> bool {
        rect_contains(self.rect, point)
    }

    fn button_style(&self) -> ButtonStyle {
        // Measurement and painting already observe the live button palette.
        // Retaining a reader preserves that boundary without rebuilding rows.
        let appearance = self.appearance.get();
        let mut style = appearance.dialog_button_style();
        style.min_width = 132.0;
        style.min_height = 22.0;
        style.font_size = 16.0;
        style.padding_y = 0.0;

        if self.handle.recording() && !appearance.has_high_contrast() {
            style.colors.text = Self::RECORDING_COLOR;
            style.colors.hover_text = Self::RECORDING_COLOR;
            style.colors.pressed_text = Self::RECORDING_COLOR;
        }

        style
    }
}

impl<Message> Widget<Message> for HotkeyButtonWidget {
    fn handle_event(&mut self, event: Event<'_>) -> Update<Message> {
        match event {
            Event::InspectLabel(hit) => {
                hit.offer(self.rect, self.clipped_label.as_deref());
                Update::none()
            }
            Event::Focused(false) | Event::WindowFocused(false) => {
                Update::redraw_if(self.handle.set_recording(false))
            }
            Event::ModifiersChanged(modifiers) => {
                self.modifiers = modifiers;
                Update::none()
            }

            Event::CursorMoved { position, .. } | Event::PointerPosition { position } => {
                // Pointer coordinates are needed for clicks, but only entering
                // or leaving the hover state changes the pixels. Repainting on
                // every move redraws the whole scroll panel at mouse poll rate.
                let was_hovered = self.contains(self.cursor_position);
                self.cursor_position = position;
                Update::redraw_if(was_hovered != self.contains(position))
            }
            Event::CursorLeft => {
                let was_hovered = self.contains(self.cursor_position);
                self.cursor_position = Point::new(-1.0, -1.0);
                Update::redraw_if(was_hovered)
            }

            Event::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                position,
                ..
            } => {
                if let Some(position) = position {
                    self.cursor_position = position;
                }

                if self.handle.recording() {
                    return Update::redraw_if(
                        !self.contains(self.cursor_position) && self.handle.set_recording(false),
                    );
                }

                if self.contains(self.cursor_position) {
                    return Update::redraw_if(self.handle.set_recording(true));
                }

                Update::none()
            }
            Event::KeyboardInput(event) => {
                if !self.handle.recording() {
                    return Update::none();
                }

                if matches!(event.logical_key, Key::Named(NamedKey::Escape))
                    && event.state == ElementState::Pressed
                    && !event.repeat
                {
                    return Update::redraw_if(self.handle.set_recording(false));
                }

                Update::redraw_if(
                    hotkey_from_key_event(event, self.modifiers)
                        .is_some_and(|hotkey| self.handle.set_value(Some(hotkey))),
                )
            }
            _ => Update::none(),
        }
    }

    fn has_focus(&self) -> bool {
        self.handle.recording()
    }

    fn clear_focus(&mut self) -> bool {
        self.handle.set_recording(false)
    }

    fn measure(&mut self, fonts: &FontContext, _available_width: f32) -> GuiResult<Measure> {
        Ok(measure_button(
            fonts,
            &self.button_style(),
            &self.button_label(),
        ))
    }

    fn layout(&mut self, _fonts: &FontContext, rect: Rect) -> GuiResult<()> {
        self.rect = rect;
        Ok(())
    }

    fn draw(
        &mut self,
        canvas: &Canvas,
        fonts: &FontContext,
        _caret_visible: bool,
    ) -> GuiResult<()> {
        let style = self.button_style();

        let button_state = ButtonVisualState {
            hovered: self.contains(self.cursor_position),
            pressed: false,
        };

        let label = self.button_label();

        let layout = draw_button(
            canvas,
            fonts,
            &style,
            ButtonProps {
                label: &label,
                rect: self.rect,
                state: button_state,
                enabled: true,
                focused: false,
            },
        );

        self.clipped_label = layout.label_clipped.then_some(label);
        if self.shows_recording_dot() {
            draw_recording_dot(
                canvas,
                self.rect,
                button_state.text_color(&style.colors, true),
            );
        }

        Ok(())
    }

    fn cursor_icon(&self) -> CursorIcon {
        if self.contains(self.cursor_position) {
            CursorIcon::Pointer
        } else {
            CursorIcon::Default
        }
    }
}

// A label is supplied by row assembly, alongside the originating popup producer.
// The clear action stays local to its retained hotkey model; it sends no window
// command and cannot register or unregister a global hotkey itself.
#[derive(Clone)]
struct ClearHotkey {
    label: &'static str,
}

impl ButtonData for ClearHotkey {
    fn label(&self) -> &str {
        self.label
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
        popups: &PopupCommandProducer,
    ) -> Self {
        Self {
            handle,
            button: compact_remove_button(
                ClearHotkey { label },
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

        Update::redraw_if(changed)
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
        HotkeyButtonWidget::RECORDING_DOT_DIAMETER * 0.5,
        &paint,
    );
}

fn rect_contains(rect: Rect, point: Point) -> bool {
    point.x >= rect.left && point.x <= rect.right && point.y >= rect.top && point.y <= rect.bottom
}

#[cfg(test)]
mod tests {
    //! Real retained hotkey values with shared control routing; no hotkey
    //! registration, native window or preference publisher is involved.

    use crate::{
        localization::{Label, SUPPORTED_LANGUAGES, resolve},
        windows::settings_table::hotkey_button::*,
    };

    use livesplit_core::SharedTimer;

    use livesplit_gui::{
        PopupCommandQueue,
        accesskit::{Action, Role, TreeId},
        graphics::text::FontMgr,
        theme::LiveAppearance,
    };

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
                    let button = HotkeyButtonWidget::new(handle.clone(), appearance.reader(), lang);

                    assert_eq!(
                        button.button_label(),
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
                        button.button_label(),
                        Binding::new(changed, lang).to_string()
                    );

                    assert!(handle.recording());
                    assert_eq!(handle.value(), Some(changed));

                    handle.set_value(None);
                    assert!(button.button_label().is_empty());
                    assert!(button.shows_recording_dot());
                    handle.set_recording(false);
                    assert!(button.button_label().is_empty());
                    assert!(!button.shows_recording_dot());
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
