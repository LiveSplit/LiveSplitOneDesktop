//! Native-owner checks for platform menu keys and focused widget requests.
//! This runs only inside the parent's ignored desktop case. Fixtures own their
//! models and preserve the user's clipboard; native lifetime stays with the runner.

use crate::{
    FrameRequest, PopupValue,
    application::tests::popup_focus_flow::scenarios::*,
    skia_safe::surfaces,
    text_input::{TextInput, TextInputStyle},
    theme::{Appearance, FONT_SIZE_TEXT_BOX},
    widgets::{
        ButtonData, ButtonWidget, MenuTarget, Row, TextInputChrome, TextInputHandle,
        TextInputWidget, Widget, WidgetEvent,
    },
};
use skia_safe::Rect;

struct Chrome;
impl TextInputChrome for Chrome {
    fn label(&self) -> &str {
        "fixture.text"
    }

    fn placeholder(&self) -> &str {
        ""
    }

    fn style(&self, _: &TextInput) -> TextInputStyle {
        Appearance::Dark.text_input_style(FONT_SIZE_TEXT_BOX)
    }
}

#[derive(Clone)]
struct Button;
impl ButtonData for Button {
    fn label(&self) -> &str {
        "fixture.button"
    }
}

pub(crate) fn check(
    runner: &mut Runner<TraceApp>,
    event_loop: &dyn ActiveEventLoop,
) -> GuiResult<()> {
    let owner = owner(runner)?;
    runner.app.effects.clear();
    route(
        runner,
        event_loop,
        owner,
        WindowEvent::ModifiersChanged(Modifiers::new(
            ModifiersState::empty(),
            ModifiersKeys::empty(),
        )),
    )?;
    callbacks(runner, &[Effect::Modifiers(ModifiersState::empty())])?;

    if cfg!(target_os = "windows") {
        route(
            runner,
            event_loop,
            owner,
            keyboard(Key::Named(NamedKey::ContextMenu)),
        )?;
        callbacks(
            runner,
            &[Effect::Keyboard(Key::Named(NamedKey::ContextMenu))],
        )?;
    }

    key(runner, event_loop, owner, NamedKey::ContextMenu)?;
    callbacks(runner, &[Effect::ContextMenu])?;
    route(
        runner,
        event_loop,
        owner,
        WindowEvent::ModifiersChanged(Modifiers::new(
            ModifiersState::SHIFT,
            ModifiersKeys::empty(),
        )),
    )?;
    callbacks(runner, &[Effect::Modifiers(ModifiersState::SHIFT)])?;
    key(runner, event_loop, owner, NamedKey::F10)?;
    callbacks(runner, &[Effect::ContextMenu])?;
    route(
        runner,
        event_loop,
        owner,
        WindowEvent::ModifiersChanged(Modifiers::new(
            ModifiersState::empty(),
            ModifiersKeys::empty(),
        )),
    )?;
    callbacks(runner, &[Effect::Modifiers(ModifiersState::empty())])?;
    let window = runner
        .windows
        .get(&OWNER_KEY)
        .ok_or_else(|| io::Error::other("context-menu owner missing"))?
        .window
        .clone();
    let event = WidgetEvent::ContextMenu {
        window: window.as_ref(),
    };

    let style = Appearance::Dark.button_style();
    let mut ordinary = ButtonWidget::with_style(Button, style.clone());
    ordinary.focus_first();
    require(
        ordinary.handle_event(event.clone()).message.is_none(),
        "Menu activated a plain button",
    )?;
    let mut menu_button = ButtonWidget::with_style(Button, style.clone()).opens_menu();
    require(
        menu_button.handle_event(event.clone()).message.is_none(),
        "Menu activated an unfocused menu button",
    )?;
    menu_button.focus_first();
    require(
        menu_button.handle_event(event.clone()).message.is_some(),
        "Menu did not activate a focused menu button",
    )?;

    let mut target = MenuTarget::new("fixture.icon", style);
    target.set_bounds(Rect::from_xywh(4.0, 6.0, 100.0, 80.0));
    require(
        target.handle_event(&event).1.is_none(),
        "unfocused icon requested a menu",
    )?;
    target.focus();

    if let WindowEvent::KeyboardInput { event: enter, .. } = keyboard(Key::Named(NamedKey::Enter)) {
        target.handle_event(&WidgetEvent::KeyboardInput(&enter));
        require(
            target.frame_request().deadline.is_some(),
            "Enter did not request its one owner callback",
        )?;
    }

    let invocation = target
        .handle_event(&event)
        .1
        .ok_or_else(|| io::Error::other("focused icon did not request a menu"))?;
    require(
        target.frame_request() == FrameRequest::default(),
        "direct Menu request retained a duplicate deferred opening",
    )?;
    let handle = PopupMenuHandle::new([PopupMenuEntry::action(FIRST_ACTION, "fixture.action")]);
    let source = PopupSourceId::new();
    require(
        invocation.open(
            &handle,
            source.clone(),
            POPUP_WIDTH,
            &runner.popup_commands.producer(),
        ),
        "icon menu request failed",
    )?;
    runner.sync_popup(event_loop)?;
    key(runner, event_loop, owner, NamedKey::Enter)?;
    require(
        runner
            .app
            .results
            .last()
            .and_then(|result| result.for_source(&source))
            == Some(PopupValue::Menu(FIRST_ACTION))
            && runner.popups.is_empty(),
        "keyboard-opened icon menu did not start on its first action",
    )?;
    runner.app.effects.clear();
    check_text_fields(runner, event_loop, window.as_ref())?;
    eprintln!(
        "[popup-flow] Menu/Shift+F10 normalized; focused menu button/icon and text field open independently of pointer; ordinary/unfocused controls stay inert"
    );
    Ok(())
}

fn check_text_fields(
    runner: &mut Runner<TraceApp>,
    event_loop: &dyn ActiveEventLoop,
    window: &dyn Window,
) -> GuiResult<()> {
    let first = TextInputHandle::new(Chrome, "é🔒中".into(), false);
    let second = TextInputHandle::new(Chrome, "second".into(), false);
    let producer = runner.popup_commands.producer();
    let mut row = Row::<()>::new()
        .push(TextInputWidget::new(first.clone(), &producer))
        .push(TextInputWidget::new(second.clone(), &producer));
    row.layout(&runner.fonts, Rect::from_wh(400.0, 60.0))?;
    let mut surface = surfaces::raster_n32_premul((400, 60))
        .ok_or_else(|| io::Error::other("text fixture surface allocation failed"))?;
    row.draw(surface.canvas(), &runner.fonts, true)?;
    row.focus_first();
    first.with_field_mut(|field| field.input.set_selection(2, 6));
    // Hover the other field without changing focus. A keyboard request must not
    // use that position for hit testing or replace the first field's selection.
    row.handle_event(WidgetEvent::PointerPosition {
        position: Point::new(350.0, 25.0),
    });
    row.handle_event(WidgetEvent::ContextMenu { window });
    require(
        first.with_field_mut(|field| field.input.selection_range()) == (2..6),
        "keyboard menu moved the Unicode selection",
    )?;
    runner.sync_popup(event_loop)?;
    require(
        runner.popups.len() == 1,
        "focused text field did not open exactly one menu",
    )?;
    runner.app.text_fields = Some(row);
    key(runner, event_loop, window.id(), NamedKey::End)?;
    key(runner, event_loop, window.id(), NamedKey::Enter)?;
    require(
        first.with_field_mut(|field| field.input.selection_range()) == (0.."é🔒中".len()),
        "text-menu Enter did not apply Select All to the focused field",
    )?;
    require(
        second.with_field_mut(|field| field.input.text().to_owned()) == "second",
        "text menu changed the other field",
    )?;
    let mut row = runner
        .app
        .text_fields
        .take()
        .ok_or_else(|| io::Error::other("text fixture owner lost its widget tree"))?;
    row.clear_focus();
    row.handle_event(WidgetEvent::ContextMenu { window });
    require(
        runner.popup_commands.drain().is_empty() && runner.popups.is_empty(),
        "unfocused text fields requested a menu",
    )?;
    runner.app.effects.clear();
    Ok(())
}
