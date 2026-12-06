//! About window presentation and the lifetime of its document images. The build
//! supplies credits and release notes. Browser actions go back to the owning
//! application, while closing this window drops its pending image work.

pub mod project;

use crate::{
    integrations::web_images,
    localization::{Label, LanguageHandle, link_menu_labels, locale, resolve},
    platform::app_icon,
    ui::{
        commands::AboutWindowCommand,
        remote_images::{DOCUMENT_LIMIT, PageImages, Progress},
        windows::{
            ABOUT_WINDOW_KEY, MAIN_WINDOW_KEY,
            about::project as about,
            dialogs::shell::{
                ActivationPolicy, DialogContent, DialogGeometry, DialogInteraction, DialogWindow,
                InitialFocus,
            },
        },
    },
};
use livesplit_core::{Lang, networking::speedrun_com::Client};
use livesplit_gui::{
    BackgroundExecutor, FontContext, GuiResult, PopupCommandProducer, RichClipboard, WindowKey,
    diagnostics,
    dpi::LogicalSize,
    graphics::{AlphaType, Canvas, ColorType, Image, ImageInfo, Paint, Rect, Sampling},
    markdown::Document,
    theme::{Appearance, AppearanceHandle},
    widgets::{
        Align, Button, ButtonData, Column, DialogScaffold, Event, HorizontalAlign, Link, Markdown,
        MarkdownLabels, Measure, Row, TextBlock, TextBlockStyle, Update, VerticalAlign, Widget,
        Wrap, WrapLayoutStyle,
    },
};
use std::{borrow::Cow, num::NonZeroUsize, rc::Rc, sync::Arc};

pub type AboutWindow = DialogWindow<AboutContent>;

// Logical pixels. Give the name more emphasis than the section headings
// while leaving the logo as the tallest part of the header.
const TITLE_FONT_SIZE: f32 = 28.0;

// Match the web profile grid in logical pixels. Fetch avatars at double density
// so typical Retina and scaled Windows displays retain detail.
const PORTRAIT_SIZE: u16 = 42;
const PORTRAIT_GAP: f32 = 4.0;
const PROFILE_GAP: f32 = 14.0;
const GEOMETRY: DialogGeometry = DialogGeometry {
    initial: LogicalSize::new(600.0, 540.0),
    minimum: LogicalSize::new(420.0, 260.0),
    resizable: true,
};

struct Profile {
    login: &'static str,
    avatar: Rc<str>,
}

pub struct AboutContent {
    language: LanguageHandle,
    document_language: Lang,
    document: Arc<Document>,
    profiles: Vec<Profile>,
    popups: PopupCommandProducer,
    clipboard: RichClipboard,
    images: PageImages,
    network: Option<(Client, BackgroundExecutor)>,
}

impl AboutWindow {
    pub fn new(
        language: LanguageHandle,
        appearance: AppearanceHandle,
        popups: PopupCommandProducer,
        clipboard: RichClipboard,
        background: Option<&BackgroundExecutor>,
    ) -> Self {
        let profiles: Vec<_> = about::CONTRIBUTORS
            .iter()
            .map(|&(id, login)| Profile {
                login,
                avatar: format!(
                    "https://avatars.githubusercontent.com/u/{id}?s={}&v=4",
                    PORTRAIT_SIZE * 2
                )
                .into(),
            })
            .collect();
        let document_language = language.get();
        let document = Arc::new(about::document(
            document_language,
            about::CHANGES,
            !profiles.is_empty(),
        ));
        let mut content = AboutContent {
            language,
            document_language,
            document,
            profiles,
            popups,
            clipboard,
            images: PageImages::default(),
            network: None,
        };
        if let Some(executor) = background
            && (!content.profiles.is_empty() || !about::CHANGES.is_empty())
        {
            match Client::new(concat!(
                env!("CARGO_PKG_NAME"),
                "/",
                env!("CARGO_PKG_VERSION")
            )) {
                Ok(client) => {
                    content.images.enable_background(executor.clone());
                    content.network = Some((client, executor.clone()));
                    content.sync_images();
                }
                Err(error) => diagnostics::report(format_args!("About image client: {error}")),
            }
        }
        Self::with_content(
            ABOUT_WINDOW_KEY,
            MAIN_WINDOW_KEY,
            GEOMETRY,
            DialogInteraction {
                focus: InitialFocus::Last,
                activation: ActivationPolicy::Immediate,
            },
            content,
            appearance,
        )
    }

    pub fn take_image_results(&mut self) -> bool {
        let content = self.content_mut();
        let progress = content.images.take_results();
        if progress != Progress::Idle {
            content.sync_images();
        }
        progress == Progress::ImageReady
    }
}

impl AboutContent {
    fn sync_images(&mut self) {
        if let Some((client, executor)) = &self.network {
            self.images.sync(
                self.profiles.len() + DOCUMENT_LIMIT,
                self.profiles
                    .iter()
                    .map(|p| p.avatar.as_ref())
                    .chain(self.document.images()),
                |url| Some(web_images::download(client, executor, url)),
            );
        }
    }

    fn body(&self, appearance: Appearance) -> impl Widget<AboutAction> + use<> {
        let lang = self.document_language;
        let heading = Row::new()
            .spacing(8.0)
            .vertical_align(VerticalAlign::Center)
            .push(LiveSplitLogoWidget::new(40.0))
            .push(
                TextBlock::new(
                    resolve(Label::MainWindowTitle, lang),
                    TextBlockStyle {
                        bold_hint: true,
                        ..appearance.heading_text_style(TITLE_FONT_SIZE)
                    },
                )
                .with_heading_level(NonZeroUsize::MIN),
            );
        let document = Markdown::new(
            self.document.clone(),
            self.images.image_handle.clone(),
            appearance.markdown_style(),
            &self.popups,
            MarkdownLabels {
                link: link_menu_labels(lang),
                document: resolve(Label::About, lang),
                copy: resolve(Label::Copy, lang),
                select_all: resolve(Label::SelectAll, lang),
            },
            self.clipboard.clone(),
            |url, label| AboutAction::Link {
                url: url.into(),
                label: label.into(),
            },
        );
        let mut body = Column::new().spacing(12.0).push(heading).push(document);
        if !self.profiles.is_empty() {
            let mut grid = Wrap::new(WrapLayoutStyle {
                space_evenly: true,
                column_gap: PROFILE_GAP,
                row_gap: PROFILE_GAP,
            });
            for profile in &self.profiles {
                let images = self.images.image_handle.clone();
                let avatar = profile.avatar.clone();
                let url: Rc<str> = format!("https://github.com/{}", profile.login).into();
                let action = AboutAction::Link {
                    url: url.clone(),
                    label: profile.login.into(),
                };
                grid = grid.push(
                    Link::with_style(action, appearance.link_style())
                        .with_destination(
                            url,
                            link_menu_labels(lang),
                            &self.popups,
                            self.clipboard.clone(),
                        )
                        .with_portrait(f32::from(PORTRAIT_SIZE), PORTRAIT_GAP, move || {
                            images.get(&avatar)
                        }),
                );
            }
            body = body.push(grid);
        }
        body
    }
}

impl DialogContent for AboutContent {
    type Action = AboutAction;
    type Command = AboutWindowCommand;

    fn refresh_content(&mut self) -> bool {
        let lang = self.language.get();
        if locale(lang) == locale(self.document_language) {
            return false;
        }
        self.document_language = lang;
        self.document = Arc::new(about::document(
            lang,
            about::CHANGES,
            !self.profiles.is_empty(),
        ));
        self.sync_images();
        true
    }

    fn build_root(&self, appearance: Appearance) -> DialogScaffold<AboutAction> {
        DialogScaffold::new(
            self.body(appearance),
            Align::new(Row::new().push(Button::with_style(
                AboutAction::Close(resolve(Label::Ok, self.language.get())),
                appearance.dialog_button_style(),
            )))
            .horizontal(HorizontalAlign::End)
            .vertical(VerticalAlign::Center),
            appearance.dialog_scroll_style(),
            appearance.dialog_footer_style(),
        )
    }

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
        Update::redraw_with(match action {
            AboutAction::Close(_) => AboutWindowCommand::Close,
            AboutAction::Link { url, .. } => AboutWindowCommand::OpenLink(url.to_string()),
        })
    }
}

#[derive(Clone)]
pub enum AboutAction {
    Link { url: Rc<str>, label: Rc<str> },
    Close(&'static str),
}

impl ButtonData for AboutAction {
    fn label(&self) -> &str {
        match self {
            Self::Link { label, .. } => label,
            Self::Close(label) => label,
        }
    }
}

struct LiveSplitLogoWidget {
    // Desired icon height in logical pixels.
    height: f32,
    rect: Rect,
    // The decoded image is cached after the first draw so that we only
    // pay the PNG decode cost once per mounted logo.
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
        // resource. Either way, we cache the resulting image per widget.
        if self.image.is_none()
            && let Some((rgba, width, height)) = app_icon::decoded_rgba()
        {
            let info = ImageInfo::new(
                (*width as i32, *height as i32),
                ColorType::RGBA8888,
                AlphaType::Unpremul,
            );

            let row_bytes = *width as usize * 4;
            self.image = Image::from_pixels(&info, rgba, row_bytes);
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

            canvas.draw_image_rect(
                image,
                None,
                draw_rect,
                Sampling::LinearMipmapLinear,
                &Paint::default(),
            );
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        localization::LiveLanguage,
        ui::{
            editor_controls::EditorControls,
            windows::{WindowContent, WindowWidget},
        },
    };
    use livesplit_gui::{
        WindowPresentation,
        accesskit::{Action, ActionRequest, Role, TreeId},
        graphics::{Color, surfaces, text::FontMgr},
        theme::LiveAppearance,
        widgets::RenderState,
    };
    use std::{
        env, fs,
        time::{Duration, Instant},
    };
    use tokio::runtime::Builder;

    #[test]
    fn about_draws_the_logo_without_a_native_window() {
        // The logo must be able to load its own artwork on the first draw,
        // including on platforms where no window requests an icon.
        let fonts = FontContext::new(FontMgr::new());
        let mut logo = LiveSplitLogoWidget::new(40.0);
        let size = logo.measure(&fonts, logo.width()).unwrap();
        let bounds = Rect::from_wh(size.width, size.height);
        logo.layout(&fonts, bounds).unwrap();

        let dimensions = (size.width.ceil() as i32, size.height.ceil() as i32);
        let mut surface = surfaces::raster_n32_premul(dimensions).unwrap();
        let canvas = surface.canvas();
        canvas.clear(Color::TRANSPARENT);
        logo.draw(canvas, &fonts, false).unwrap();

        let info = ImageInfo::new(dimensions, ColorType::RGBA8888, AlphaType::Premul);
        let stride = info.min_row_bytes();
        let mut pixels = vec![0; stride * dimensions.1 as usize];
        assert!(canvas.read_pixels(&info, &mut pixels, stride, (0, 0)));
        assert!(pixels.as_chunks::<4>().0.iter().any(|rgba| rgba[3] != 0));
    }

    #[test]
    fn resizing_reflows_about_text_and_keeps_ok_at_the_bottom() {
        let lang = Lang::English;
        let mut window = AboutWindow::new(
            LiveLanguage::new(lang).reader(),
            LiveAppearance::new(Appearance::Light).reader(),
            EditorControls::for_tests().popups,
            RichClipboard::default(),
            None,
        );
        let definition = window.definition(None);
        assert!(definition.resizable);
        assert_eq!(definition.min_surface_size, Some(GEOMETRY.minimum.into()));

        let fonts = FontContext::new(FontMgr::new());
        let mut layout = |size: LogicalSize<f64>| {
            let (tree, _) = window
                .accessibility_tree(
                    &definition.title,
                    &fonts,
                    size.width as f32,
                    size.height as f32,
                )
                .unwrap()
                .into_parts();
            let bounds = |role, label| {
                tree.nodes
                    .iter()
                    .find(|(_, node)| {
                        node.role() == role
                            && (if role == Role::Label {
                                node.value()
                            } else {
                                node.label()
                            }) == Some(resolve(label, lang))
                    })
                    .and_then(|(_, node)| node.bounds())
                    .unwrap()
            };
            let ok = bounds(Role::Button, Label::Ok);
            assert!(ok.x0 >= 0.0 && ok.y0 >= 0.0 && ok.x1 <= size.width && ok.y1 <= size.height);
            let description = bounds(Role::Label, Label::AboutDescription);
            (description.y1 - description.y0, size.height - ok.y1)
        };
        let narrow = layout(GEOMETRY.minimum);
        let wide = layout(LogicalSize::new(1000.0, 700.0));
        assert!(wide.0 < narrow.0, "wider text wraps onto fewer lines");
        assert_eq!(wide.1, narrow.1, "the footer keeps its bottom inset");
        assert_eq!(layout(GEOMETRY.minimum), narrow);
    }

    #[test]
    #[ignore = "downloads public avatars and requires a build with contributor credits"]
    fn public_profiles_load_and_render_in_the_about_window() {
        let runtime = Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        let executor = BackgroundExecutor::for_test_runtime(runtime.handle());
        let mut about = AboutWindow::new(
            LiveLanguage::new(Lang::English).reader(),
            LiveAppearance::new(Appearance::Dark).reader(),
            EditorControls::for_tests().popups,
            RichClipboard::default(),
            Some(&executor),
        );
        assert!(!about.content().profiles.is_empty());
        let deadline = Instant::now() + Duration::from_secs(90);
        while about.content().images.loading_images() {
            assert!(Instant::now() < deadline, "image queue failed to drain");
            about.take_image_results();
            std::thread::sleep(Duration::from_millis(10));
        }
        let profile = &about.content().profiles[0];
        assert!(
            about
                .content()
                .images
                .image_handle
                .get(&profile.avatar)
                .is_some()
        );
        let login = profile.login;
        let fonts = FontContext::new(FontMgr::new());
        let (width, height) = (
            GEOMETRY.initial.width as i32,
            GEOMETRY.initial.height as i32,
        );
        let mut surface = surfaces::raster_n32_premul((width, height)).unwrap();
        about
            .render(
                surface.canvas(),
                &fonts,
                width as f32,
                height as f32,
                RenderState::default(),
            )
            .unwrap();
        if let Some(path) = env::var_os("LSO_TEST_RENDER_PATH") {
            fs::write(path, surface.image_snapshot().encode_png().unwrap()).unwrap();
        }
        let (tree, paths) = about
            .accessibility_tree("About", &fonts, width as f32, height as f32)
            .unwrap()
            .into_parts();
        let (id, _) = tree
            .nodes
            .iter()
            .find(|(_, n)| n.role() == Role::Link && n.label() == Some(login))
            .unwrap();
        let update = about.handle_accessibility_action(
            &paths[id],
            &ActionRequest {
                action: Action::Click,
                target_tree: TreeId::ROOT,
                target_node: *id,
                data: None,
            },
        );
        assert!(matches!(
            update.message,
            Some(AboutWindowCommand::OpenLink(url))
                if url == format!("https://github.com/{login}")
        ));
    }
}
