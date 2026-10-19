//! About body, source-link actions and cached logo drawing.
//!
//! The shared dialog shell owns native definition, presentation and initial-focus
//! routing. Native link launching and icon decoding belong to platform services.
//! Callers supply live language and captured appearance; the retained body owns
//! its Skia image, and source-link errors remain a separate workflow issue.

use livesplit_gui::{
    FontContext, GuiResult, WindowKey,
    skia_safe::{
        AlphaType, Canvas, ColorType, Data, FilterMode, Image, ImageInfo, MipmapMode, Paint, Rect,
        SamplingOptions, images,
    },
    theme::Appearance,
    widgets::{
        Align, ButtonData, ButtonWidget, Column, DialogScaffold, HorizontalAlign, LinkWidget, Row,
        TextBlockStyle, TextBlockWidget, VerticalAlign, Widget, WidgetEvent, WidgetMeasure,
        WidgetUpdate,
    },
    winit::dpi::LogicalSize,
};
use std::borrow::Cow;

use crate::{
    app_icon,
    localization::{Label, LanguageHandle, resolve},
    platform::browser::open_source_link as open_in_browser,
    window_commands::AboutWindowCommand,
};

use super::{
    ABOUT_WINDOW_KEY, MAIN_WINDOW_KEY,
    dialog_shell::{
        ActivationPolicy, DialogContent, DialogGeometry, DialogInteraction, DialogWindow,
        InitialFocus,
    },
};

const SOURCE_URL: &str = "https://github.com/LiveSplit/LiveSplitOne";

pub(crate) type AboutWindow = DialogWindow<AboutContent>;

pub(crate) struct AboutContent {
    language: LanguageHandle,
}

// Logical client dimensions retain the logo, informational body and footer layout.
const GEOMETRY: DialogGeometry = DialogGeometry {
    initial: LogicalSize::new(520.0, 320.0),
    minimum: LogicalSize::new(420.0, 260.0),
};

impl AboutWindow {
    pub fn new(language: LanguageHandle, appearance: Appearance) -> Self {
        // The About body starts with informational links. Focusing the
        // footer first makes the default action the non-destructive OK
        // button while still keeping the links reachable via Tab.
        let root = about_root(language.clone(), appearance);
        Self::with_content(
            ABOUT_WINDOW_KEY,
            MAIN_WINDOW_KEY,
            GEOMETRY,
            DialogInteraction {
                focus: InitialFocus::Last,
                activation: ActivationPolicy::Immediate,
            },
            AboutContent { language },
            root,
        )
    }
}

impl DialogContent for AboutContent {
    type Action = AboutAction;
    type Command = AboutWindowCommand;
    fn title(&self) -> Cow<'_, str> {
        Cow::Owned(format!(
            "{} {}",
            resolve(Label::About, self.language.get()),
            resolve(Label::MainWindowTitle, self.language.get())
        ))
    }
    fn default_command(&self, _key: WindowKey) -> Option<AboutWindowCommand> {
        None
    }
    fn cancel_command(&self, _key: WindowKey) -> Option<AboutWindowCommand> {
        Some(AboutWindowCommand::Close)
    }
    fn activate(&self, _key: WindowKey, action: AboutAction) -> WidgetUpdate<AboutWindowCommand> {
        match action {
            AboutAction::Close(_) => WidgetUpdate::redraw_with(AboutWindowCommand::Close),
            AboutAction::OpenRepositoryVersion(_) | AboutAction::OpenRepositorySource(_) => {
                let _ = open_in_browser(SOURCE_URL);
                WidgetUpdate::redraw()
            }
        }
    }
}

#[derive(Clone)]
pub(crate) enum AboutAction {
    OpenRepositoryVersion(LanguageHandle),
    OpenRepositorySource(LanguageHandle),
    Close(LanguageHandle),
}

impl ButtonData for AboutAction {
    fn label(&self) -> &str {
        match self {
            Self::OpenRepositoryVersion(language) => &VERSION_BUTTON_LABELS
                .get_or_init(build_version_button_labels)[lang_index(language.get())],
            Self::OpenRepositorySource(language) => resolve(Label::AboutViewSource, language.get()),
            Self::Close(language) => resolve(Label::Ok, language.get()),
        }
    }
}

fn about_root(language: LanguageHandle, appearance: Appearance) -> DialogScaffold<AboutAction> {
    DialogScaffold::new(
        about_body(&language, appearance),
        Align::new(Row::new().push(ButtonWidget::with_style(
            AboutAction::Close(language),
            appearance.dialog_button_style(),
        )))
        .horizontal(HorizontalAlign::End)
        .vertical(VerticalAlign::Center),
        appearance.dialog_scroll_style(),
        appearance.dialog_footer_style(),
    )
}

fn about_body(
    language: &LanguageHandle,
    appearance: Appearance,
) -> impl Widget<AboutAction> + use<> {
    // Informational text is a construction-time snapshot, while actionable
    // labels remain live. Retaining the tree also retains focus and decoded art.
    let lang = language.get();
    Column::new()
        .spacing(12.0)
        .push(
            Row::new()
                .spacing(8.0)
                .vertical_align(VerticalAlign::Center)
                .push(LiveSplitLogoWidget::new(45.0))
                .push(TextBlockWidget::new(
                    resolve(Label::MainWindowTitle, lang),
                    TextBlockStyle {
                        bold_hint: true,
                        ..appearance.heading_text_style(24.0)
                    },
                )),
        )
        .push(
            Align::new(LinkWidget::with_style(
                AboutAction::OpenRepositoryVersion(language.clone()),
                {
                    let mut style = appearance.link_style();
                    style.font_size = 12.0;
                    style
                },
            ))
            .horizontal(HorizontalAlign::Start),
        )
        .push(TextBlockWidget::new(
            resolve(Label::AboutDescription, lang),
            TextBlockStyle {
                wrap: true,
                ..appearance.body_text_style()
            },
        ))
        .push(
            Align::new(LinkWidget::with_style(
                AboutAction::OpenRepositorySource(language.clone()),
                {
                    let mut style = appearance.link_style();
                    style.font_size = 12.0;
                    style
                },
            ))
            .horizontal(HorizontalAlign::Start),
        )
}

// Keep stable references for ButtonData::label while still supporting
// runtime language switching by indexing a per-language label table.
static VERSION_BUTTON_LABELS: std::sync::OnceLock<[String; 14]> = std::sync::OnceLock::new();

fn build_version_button_labels() -> [String; 14] {
    [
        version_button_label_for(livesplit_core::Lang::English),
        version_button_label_for(livesplit_core::Lang::Dutch),
        version_button_label_for(livesplit_core::Lang::French),
        version_button_label_for(livesplit_core::Lang::German),
        version_button_label_for(livesplit_core::Lang::Italian),
        version_button_label_for(livesplit_core::Lang::Portuguese),
        version_button_label_for(livesplit_core::Lang::Polish),
        version_button_label_for(livesplit_core::Lang::Russian),
        version_button_label_for(livesplit_core::Lang::Spanish),
        version_button_label_for(livesplit_core::Lang::BrazilianPortuguese),
        version_button_label_for(livesplit_core::Lang::ChineseSimplified),
        version_button_label_for(livesplit_core::Lang::ChineseTraditional),
        version_button_label_for(livesplit_core::Lang::Japanese),
        version_button_label_for(livesplit_core::Lang::Korean),
    ]
}

fn version_button_label_for(lang: livesplit_core::Lang) -> String {
    format!(
        "{} {}",
        resolve(Label::AboutVersionPrefix, lang),
        env!("CARGO_PKG_VERSION")
    )
}

fn lang_index(lang: livesplit_core::Lang) -> usize {
    match lang {
        livesplit_core::Lang::English => 0,
        livesplit_core::Lang::Dutch => 1,
        livesplit_core::Lang::French => 2,
        livesplit_core::Lang::German => 3,
        livesplit_core::Lang::Italian => 4,
        livesplit_core::Lang::Portuguese => 5,
        livesplit_core::Lang::Polish => 6,
        livesplit_core::Lang::Russian => 7,
        livesplit_core::Lang::Spanish => 8,
        livesplit_core::Lang::BrazilianPortuguese => 9,
        livesplit_core::Lang::ChineseSimplified => 10,
        livesplit_core::Lang::ChineseTraditional => 11,
        livesplit_core::Lang::Japanese => 12,
        livesplit_core::Lang::Korean => 13,
    }
}

struct LiveSplitLogoWidget {
    // Desired icon height in logical pixels.
    height: f32,
    rect: Rect,
    // The decoded Skia image is cached after the first draw so that we only
    // pay the PNG decode cost once for the lifetime of the About window.
    image: Option<Image>,
}

impl LiveSplitLogoWidget {
    fn new(height: f32) -> Self {
        Self {
            height,
            rect: Rect::new_empty(),
            image: None,
        }
    }

    fn width(&self) -> f32 {
        // Match the original SVG viewBox aspect ratio so the icon slot is not square.
        self.height * (1000.0 / 950.0)
    }
}

impl Widget<AboutAction> for LiveSplitLogoWidget {
    fn handle_event(&mut self, _event: WidgetEvent<'_>) -> WidgetUpdate<AboutAction> {
        WidgetUpdate::none()
    }

    fn measure(&mut self, _fonts: &FontContext, _available_width: f32) -> GuiResult<WidgetMeasure> {
        Ok(WidgetMeasure {
            width: self.width(),
            height: self.height,
        })
    }

    fn layout(&mut self, _fonts: &FontContext, rect: Rect) -> GuiResult<()> {
        self.rect = Rect::from_xywh(rect.left, rect.top, self.width(), self.height);
        Ok(())
    }

    fn draw(
        &mut self,
        canvas: &Canvas,
        _fonts: &FontContext,
        _caret_visible: bool,
    ) -> GuiResult<()> {
        // Decode the PNG exactly once. `include_bytes!` embeds it at compile
        // time on non-Windows, while Windows decodes from the embedded `.ico`
        // resource. Either way, we cache the resulting Skia image per widget.
        if self.image.is_none()
            && let Some((rgba, width, height)) = app_icon::decoded_rgba()
        {
            let info = ImageInfo::new(
                (*width as i32, *height as i32),
                ColorType::RGBA8888,
                AlphaType::Unpremul,
                None,
            );
            let row_bytes = *width as usize * 4;
            self.image = images::raster_from_data(&info, Data::new_copy(rgba), row_bytes);
        }

        if let Some(image) = &self.image {
            // Use a high-quality bilinear + mipmap filter when scaling down so
            // the icon stays crisp at small logical sizes.
            //
            // We also draw with contain-fit to guarantee the decoded bitmap never
            // gets stretched when the destination slot aspect differs.
            let src_width = image.width() as f32;
            let src_height = image.height() as f32;
            if src_width <= 0.0 || src_height <= 0.0 {
                return Ok(());
            }

            let scale = (self.rect.width() / src_width)
                .min(self.rect.height() / src_height)
                .max(0.0);
            let draw_width = src_width * scale;
            let draw_height = src_height * scale;
            let draw_rect = Rect::from_xywh(
                self.rect.left + ((self.rect.width() - draw_width) * 0.5).max(0.0),
                self.rect.top + ((self.rect.height() - draw_height) * 0.5).max(0.0),
                draw_width,
                draw_height,
            );

            canvas.draw_image_rect_with_sampling_options(
                image,
                None,
                draw_rect,
                SamplingOptions::new(FilterMode::Linear, MipmapMode::Linear),
                &Paint::default(),
            );
        }

        Ok(())
    }
}
