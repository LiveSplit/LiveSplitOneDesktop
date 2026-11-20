//! Button content storage and cached decorative vector geometry.
//!
//! Controls own interaction and provide the current visual/enabled state. Icon
//! style callbacks are explicit caller inputs; they may read UI-thread models but
//! must not mutate controls or open popups. Geometry is parsed once per control.

use crate::{
    FontContext, GuiResult,
    graphics::{Canvas, Rect},
    widgets::{
        ButtonProps, ButtonVisualState, Event, Icon, IconDefinition, IconParseError, IconStyle,
        Measure, Update, Widget,
    },
};

use std::rc::Rc;

type FacePainter<T> =
    dyn FnMut(&T, &Canvas, &FontContext, ButtonProps<'_>) -> GuiResult<Option<Rc<str>>>;

pub(crate) enum Content<T> {
    Painted(Box<FacePainter<T>>),
    Custom(Box<dyn Widget<T>>),
    Icon(Box<StyledIcon>),
}

impl<T> Content<T> {
    pub(crate) fn icon(
        definition: &'static IconDefinition,
        style: impl Fn(ButtonVisualState, bool) -> IconStyle + 'static,
    ) -> Result<Self, IconParseError> {
        Ok(Self::Icon(Box::new(StyledIcon {
            icon: Icon::from_definition(definition)?,
            style: Box::new(style),
        })))
    }

    pub(crate) fn widget(
        &mut self,
        state: ButtonVisualState,
        enabled: bool,
    ) -> Option<&mut dyn Widget<T>> {
        match self {
            Self::Painted(_) => None,
            Self::Custom(child) => Some(child.as_mut()),
            Self::Icon(child) => {
                child.icon.set_style((child.style)(state, enabled));
                Some(child.as_mut())
            }
        }
    }
}

pub(crate) struct StyledIcon {
    icon: Icon,
    style: Box<dyn Fn(ButtonVisualState, bool) -> IconStyle>,
}

impl<T> Widget<T> for StyledIcon {
    fn handle_event(&mut self, _: Event<'_>) -> Update<T> {
        Update::none()
    }

    fn measure(&mut self, fonts: &FontContext, width: f32) -> GuiResult<Measure> {
        <Icon as Widget<T>>::measure(&mut self.icon, fonts, width)
    }

    fn layout(&mut self, fonts: &FontContext, rect: Rect) -> GuiResult<()> {
        <Icon as Widget<T>>::layout(&mut self.icon, fonts, rect)
    }

    fn draw(&mut self, canvas: &Canvas, fonts: &FontContext, caret: bool) -> GuiResult<()> {
        <Icon as Widget<T>>::draw(&mut self.icon, canvas, fonts, caret)
    }
}
