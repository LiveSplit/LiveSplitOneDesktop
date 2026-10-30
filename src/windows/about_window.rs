//! About body, source-link actions and cached logo drawing.
//!
//! The shared dialog shell owns native definition, presentation and initial-focus
//! routing. Native link launching and icon decoding belong to platform services.
//! Callers supply live language and captured appearance; the retained body owns
//! its Skia image. Link failures return explicit commands to open an owned error
//! dialog without closing About or losing its keyboard focus state.

use crate::{
    app_icon,
    localization::{Label, LanguageHandle, resolve},
    platform::browser::open_source_link as open_in_browser,
    window_commands::{AboutWindowCommand, MessageDialogKind},
    windows::{
        ABOUT_WINDOW_KEY, MAIN_WINDOW_KEY,
        dialog_shell::{
            ActivationPolicy, DialogContent, DialogGeometry, DialogInteraction, DialogWindow,
            InitialFocus,
        },
    },
};
use livesplit_core::Lang;
use livesplit_gui::{
    FontContext, GuiResult, WindowKey,
    skia_safe::{
        AlphaType, Canvas, ColorType, Data, FilterMode, Image, ImageInfo, MipmapMode, Paint, Rect,
        SamplingOptions, images,
    },
    theme::Appearance,
    widgets::{
        Align, Button, ButtonData, Column, DialogScaffold, Event, HorizontalAlign, Link, Measure,
        Row, TextBlock, TextBlockStyle, Update, VerticalAlign, Widget,
    },
    winit::dpi::LogicalSize,
};
use std::{borrow::Cow, io, sync::OnceLock};

const SOURCE_URL: &str = "https://github.com/LiveSplit/LiveSplitOne";

pub type AboutWindow = DialogWindow<AboutContent>;

pub struct AboutContent {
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

    fn activate(&self, _key: WindowKey, action: AboutAction) -> Update<AboutWindowCommand> {
        match action {
            AboutAction::Close(_) => Update::redraw_with(AboutWindowCommand::Close),
            AboutAction::OpenRepositoryVersion(_) | AboutAction::OpenRepositorySource(_) => {
                self.open_repository(open_in_browser)
            }
        }
    }
}

impl AboutContent {
    // Inject only the fallible launch operation, so error delivery can be checked
    // without opening a browser or creating a native dialog.
    fn open_repository(
        &self,
        open: impl FnOnce(&str) -> io::Result<()>,
    ) -> Update<AboutWindowCommand> {
        match open(SOURCE_URL) {
            Ok(()) => Update::redraw(),
            Err(error) => Update::redraw_with(AboutWindowCommand::OpenMessageDialog {
                title: resolve(Label::OpenBrowserFailedTitle, self.language.get()).to_owned(),
                description: error.to_string(),
                kind: MessageDialogKind::Error,
            }),
        }
    }
}

#[derive(Clone)]
pub enum AboutAction {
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
        Align::new(Row::new().push(Button::with_style(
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
                .push(TextBlock::new(
                    resolve(Label::MainWindowTitle, lang),
                    TextBlockStyle {
                        bold_hint: true,
                        ..appearance.heading_text_style(24.0)
                    },
                )),
        )
        .push(
            Align::new(Link::with_style(
                AboutAction::OpenRepositoryVersion(language.clone()),
                {
                    let mut style = appearance.link_style();
                    style.font_size = 12.0;
                    style
                },
            ))
            .horizontal(HorizontalAlign::Start),
        )
        .push(TextBlock::new(
            resolve(Label::AboutDescription, lang),
            TextBlockStyle {
                wrap: true,
                ..appearance.body_text_style()
            },
        ))
        .push(
            Align::new(Link::with_style(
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
static VERSION_BUTTON_LABELS: OnceLock<[String; 14]> = OnceLock::new();

fn build_version_button_labels() -> [String; 14] {
    [
        version_button_label_for(Lang::English),
        version_button_label_for(Lang::Dutch),
        version_button_label_for(Lang::French),
        version_button_label_for(Lang::German),
        version_button_label_for(Lang::Italian),
        version_button_label_for(Lang::Portuguese),
        version_button_label_for(Lang::Polish),
        version_button_label_for(Lang::Russian),
        version_button_label_for(Lang::Spanish),
        version_button_label_for(Lang::BrazilianPortuguese),
        version_button_label_for(Lang::ChineseSimplified),
        version_button_label_for(Lang::ChineseTraditional),
        version_button_label_for(Lang::Japanese),
        version_button_label_for(Lang::Korean),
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
        Lang::English => 0,
        Lang::Dutch => 1,
        Lang::French => 2,
        Lang::German => 3,
        Lang::Italian => 4,
        Lang::Portuguese => 5,
        Lang::Polish => 6,
        Lang::Russian => 7,
        Lang::Spanish => 8,
        Lang::BrazilianPortuguese => 9,
        Lang::ChineseSimplified => 10,
        Lang::ChineseTraditional => 11,
        Lang::Japanese => 12,
        Lang::Korean => 13,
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
    fn handle_event(&mut self, _event: Event<'_>) -> Update<AboutAction> {
        Update::none()
    }

    fn measure(&mut self, _fonts: &FontContext, _available_width: f32) -> GuiResult<Measure> {
        Ok(Measure {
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

#[cfg(test)]
mod tests {
    use crate::{
        localization::{LiveLanguage, SUPPORTED_LANGUAGES},
        windows::about_window::*,
    };

    #[test]
    fn link_failures_return_localized_dialog_commands_and_success_keeps_about_open() {
        for &lang in SUPPORTED_LANGUAGES {
            let content = AboutContent {
                language: LiveLanguage::new(lang).reader(),
            };
            let update = content.open_repository(|url| {
                assert_eq!(url, SOURCE_URL);
                Err(io::Error::other("fixture.browser.failure"))
            });
            let Some(AboutWindowCommand::OpenMessageDialog {
                title,
                description,
                kind,
            }) = update.message
            else {
                panic!("a launch failure must return its dialog in the same update");
            };
            assert!(update.needs_redraw && kind == MessageDialogKind::Error);
            assert_eq!(title, resolve(Label::OpenBrowserFailedTitle, lang));
            assert_eq!(description, "fixture.browser.failure");
            assert!(content.open_repository(|_| Ok(())).message.is_none());
        }
    }
}
