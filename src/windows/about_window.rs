//! About-window content, source-link actions and cached logo drawing.
//!
//! Native link launching and icon decoding belong to platform services. Callers
//! supply a live language handle and captured appearance, retaining UI-thread
//! event/layout routing. Styles stay construction snapshots. This
//! widget owns its Skia image; source-link errors remain a separate workflow issue.

use livesplit_gui::FrameRequest;
use livesplit_gui::{
    AccessibilityBuilder, AccessibilityTreeState, FontContext, GuiResult, WindowDefinition,
    accesskit::ActionRequest,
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
    winit::{
        cursor::CursorIcon,
        dpi::LogicalSize,
        event::ElementState,
        keyboard::{Key, NamedKey},
        window::{Theme, WindowAttributes},
    },
};

use crate::{
    app_icon,
    localization::{Label, LanguageHandle, resolve},
    platform::browser::open_source_link as open_in_browser,
    window_commands::AboutWindowCommand,
};

use super::{
    ABOUT_WINDOW_KEY, MAIN_WINDOW_KEY, WindowContent, WindowWidget, with_main_window_icon,
};

const SOURCE_URL: &str = "https://github.com/LiveSplit/LiveSplitOne";

pub(crate) struct AboutWindow {
    root: DialogScaffold<AboutAction>,
    initial_focus_applied: bool,
    language: LanguageHandle,
}

impl AboutWindow {
    pub fn new(language: LanguageHandle, appearance: Appearance) -> Self {
        Self {
            root: about_root(language.clone(), appearance),
            initial_focus_applied: false,
            language,
        }
    }

    fn close_update(&self) -> WidgetUpdate<AboutWindowCommand> {
        WidgetUpdate::redraw_with(AboutWindowCommand::Close)
    }
}

impl WindowContent for AboutWindow {
    fn definition(&self, theme: Option<Theme>) -> WindowDefinition {
        WindowDefinition::new(
            ABOUT_WINDOW_KEY,
            with_main_window_icon(
                WindowAttributes::default()
                    .with_title(format!(
                        "{} {}",
                        resolve(Label::About, self.language.get()),
                        resolve(Label::MainWindowTitle, self.language.get())
                    ))
                    .with_resizable(false)
                    .with_surface_size(LogicalSize::new(520.0, 320.0))
                    .with_min_surface_size(LogicalSize::new(420.0, 260.0)),
            ),
        )
        .dialog(MAIN_WINDOW_KEY)
        .theme(theme)
    }

    fn accessibility_tree(
        &mut self,
        window_title: &str,
        fonts: &FontContext,
        width: f32,
        height: f32,
    ) -> GuiResult<AccessibilityTreeState> {
        self.root
            .layout(fonts, Rect::from_xywh(0.0, 0.0, width, height))?;
        let mut builder =
            AccessibilityBuilder::new(window_title, Rect::from_xywh(0.0, 0.0, width, height));
        let mut path = Vec::new();
        let mut nodes = Vec::new();
        self.root
            .append_accessibility(&mut builder, &mut path, &mut nodes);
        Ok(builder.finish(nodes))
    }
}

impl livesplit_gui::WindowPresentation for AboutWindow {
    fn frame_request(&self) -> FrameRequest {
        self.root.frame_request()
    }

    fn render(
        &mut self,
        canvas: &Canvas,
        fonts: &FontContext,
        width: f32,
        height: f32,
        render_state: livesplit_gui::widgets::RenderState,
    ) -> GuiResult<Option<LogicalSize<f64>>> {
        self.root
            .render(canvas, fonts, width, height, render_state)
            .map(|()| None)
    }

    fn ime_allowed(&self) -> bool {
        self.root.ime_allowed()
    }

    fn ime_cursor_area(&self) -> Option<livesplit_gui::ImeCursorArea> {
        self.root.ime_cursor_area()
    }

    fn cursor_icon(&self) -> CursorIcon {
        self.root.cursor_icon()
    }
}

impl WindowWidget for AboutWindow {
    type Command = AboutWindowCommand;

    fn handle_event(&mut self, event: WidgetEvent<'_>) -> WidgetUpdate<AboutWindowCommand> {
        match &event {
            WidgetEvent::Focused(true) if !self.initial_focus_applied => {
                self.initial_focus_applied = true;
                // The About body starts with informational links. Focusing the
                // footer first makes the default action the non-destructive OK
                // button while still keeping the links reachable via Tab.
                return WidgetUpdate::redraw_if(self.root.focus_last());
            }
            WidgetEvent::KeyboardInput(key_event) if key_event.state == ElementState::Pressed => {
                if matches!(key_event.logical_key, Key::Named(NamedKey::Escape)) {
                    return self.close_update();
                }
            }
            _ => {}
        }

        let update = self.root.handle_event(event);
        if let Some(action) = update.message {
            return match action {
                AboutAction::Close(_) => self.close_update(),
                AboutAction::OpenRepositoryVersion(_) | AboutAction::OpenRepositorySource(_) => {
                    let _ = open_in_browser(SOURCE_URL);
                    WidgetUpdate::redraw()
                }
            };
        }

        WidgetUpdate {
            needs_redraw: update.needs_redraw,
            message: None,
        }
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> WidgetUpdate<AboutWindowCommand> {
        let update = self.root.handle_accessibility_action(path, request);
        if let Some(action) = update.message {
            return match action {
                AboutAction::Close(_) => self.close_update(),
                AboutAction::OpenRepositoryVersion(_) | AboutAction::OpenRepositorySource(_) => {
                    let _ = open_in_browser(SOURCE_URL);
                    WidgetUpdate::redraw()
                }
            };
        }
        WidgetUpdate {
            needs_redraw: update.needs_redraw,
            message: None,
        }
    }
}

#[derive(Clone)]
enum AboutAction {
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
