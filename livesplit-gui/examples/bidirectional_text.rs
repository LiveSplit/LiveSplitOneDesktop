//! Interactive comparison of selectable Markdown and an ordinary multiline field.
//! Both receive the same logical text. The example supplies fixture labels only
//! and leaves shaping, selection, editing and clipboard handling to the widgets.

#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

use livesplit_gui::{
    AccessibilityBuilder, AccessibilityTreeState, Application, EditingContext, FontContext,
    FrameRequest, GuiResult, ImeCursorArea, NativeModalHost, NativeTextBodies, PopupCommandQueue,
    RichClipboard, WindowContent, WindowDefinition, WindowKey, WindowPresentation, WindowTheme,
    accesskit::ActionRequest,
    dpi::LogicalSize,
    graphics::{Canvas, Rect, text::TextDirection},
    input::CursorIcon,
    markdown::Document,
    run_application,
    text_input::{
        self, TextInputContextMenuLabels, TextInputContextMenuLabelsHandle, TextInputStyle,
    },
    theme::{Appearance, LiveAppearance},
    widgets::{
        Column, Event, Flexible, LinkMenuLabels, Markdown, MarkdownImageHandle, MarkdownLabels,
        RenderState, TextBlock, TextInput, TextInputChrome, TextInputHandle, Update, Widget,
    },
};
use std::sync::Arc;

const TITLE: &str = "Bidirectional text";
const EDITOR: &str = "Multiline text field";
const RTL_EDITOR: &str = "Explicit right-to-left field";
const KEY: WindowKey = WindowKey::new(1);
// Keep labels out of the samples. Prefixing every paragraph with an English
// identifier would change its first strong character and mask direction bugs.
const SAMPLES: &[&str] = &[
    "abc אבג def",
    "Left to right.",
    "שלום עולם",
    "Split (שלום) 12.34 / Any%",
    "العربية (12.34) — Final Split",
    "אבג abc דהו",
    "Checkpoint 1: مَرْحَبًا — (שָׁלוֹם) — cafe\u{301} 🎨 / 02:45. Resize this window to wrap the line.",
];

struct Field(&'static str);

impl TextInputChrome for Field {
    fn style(&self, _: &text_input::TextInput) -> TextInputStyle {
        Appearance::Dark.text_input_style(18.0)
    }

    fn accessibility_label(&self) -> &str {
        self.0
    }
}

struct Example {
    root: Column<()>,
    open: bool,
}

impl Application for Example {
    type Command = ();
    type Content<'a> = &'a mut Self;

    fn content(&self, _: WindowKey) -> Option<&dyn WindowPresentation> {
        Some(self)
    }

    fn content_mut(&mut self, _: WindowKey) -> Option<&mut Self> {
        Some(self)
    }

    fn apply_window_update(&mut self, update: Update<()>) -> bool {
        update.needs_redraw
    }

    fn windows(&self) -> Vec<WindowDefinition> {
        if self.open {
            vec![
                WindowDefinition::new(KEY, TITLE)
                    .surface_size(LogicalSize::new(640.0, 620.0))
                    .min_surface_size(LogicalSize::new(350.0, 480.0))
                    .theme(Some(WindowTheme::Dark)),
            ]
        } else {
            Vec::new()
        }
    }

    fn take_global_redraw_request(&mut self) -> bool {
        false
    }

    fn on_window_opened(&mut self, _: WindowKey, _: NativeModalHost) -> GuiResult<()> {
        Ok(())
    }

    fn on_window_close_requested(&mut self, _: WindowKey) -> bool {
        self.open = false;
        true
    }

    fn on_window_closed(&mut self, _: WindowKey) {
        self.open = false;
    }

    fn on_system_theme_changed(&mut self, _: Option<WindowTheme>) {}
}

impl WindowPresentation for Example {
    fn frame_request(&self) -> FrameRequest {
        self.root.frame_request()
    }

    fn render(
        &mut self,
        canvas: &Canvas,
        fonts: &FontContext,
        width: f32,
        height: f32,
        state: RenderState,
    ) -> GuiResult<Option<LogicalSize<f64>>> {
        const MARGIN: f32 = 16.0;
        canvas.clear(Appearance::Dark.panel_background_color());
        let bounds = Rect::from_xywh(MARGIN, MARGIN, width - 2.0 * MARGIN, height - 2.0 * MARGIN);
        self.root.measure(fonts, bounds.width())?;
        self.root.layout(fonts, bounds)?;
        self.root.draw(canvas, fonts, state.caret_visible)?;
        Ok(None)
    }

    fn ime_allowed(&self) -> bool {
        self.root.ime_allowed()
    }

    fn ime_cursor_area(&self) -> Option<ImeCursorArea> {
        self.root.ime_cursor_area()
    }

    fn editing(&self) -> Option<EditingContext> {
        self.root.editing()
    }

    fn present_native_text(&mut self, bodies: NativeTextBodies<'_>) {
        self.root.handle_event(bodies.event());
    }

    fn cursor_icon(&self) -> CursorIcon {
        self.root.cursor_icon()
    }
}

impl WindowContent for Example {
    type Command = ();

    fn handle_event(&mut self, event: Event<'_>) -> Update<()> {
        self.root.handle_event(event)
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> Update<()> {
        self.root.handle_accessibility_action(path, request)
    }

    fn accessibility_update(
        &mut self,
        title: &str,
        _: &FontContext,
        width: f32,
        height: f32,
    ) -> Option<AccessibilityTreeState> {
        let mut tree = AccessibilityBuilder::new(title, Rect::from_wh(width, height));
        let mut nodes = Vec::new();
        self.root
            .append_accessibility(&mut tree, &mut Vec::new(), &mut nodes);
        Some(tree.finish(nodes))
    }
}

fn main() -> GuiResult<()> {
    let theme = Appearance::Dark;
    let queue = PopupCommandQueue::new();
    let popups = queue.producer();
    let labels = MarkdownLabels {
        link: LinkMenuLabels {
            open: "Open",
            copy_address: "Copy link address",
        },
        document: "Selectable Markdown",
        copy: "Copy",
        select_all: "Select all",
    };
    let markdown = Markdown::new(
        Arc::new(Document::parse(&SAMPLES.join("\n\n"))),
        MarkdownImageHandle::default(),
        theme.markdown_style(),
        &popups,
        labels,
        RichClipboard::default(),
        |_, _| (),
    );
    let field = TextInput::new(
        TextInputHandle::new(Field(EDITOR), SAMPLES.join("\n"), true),
        &popups,
    );
    let rtl = TextInputHandle::new(Field(RTL_EDITOR), SAMPLES[0].into(), false);
    rtl.with_field_mut(|field| field.input.set_writing_direction(Some(TextDirection::RTL)));
    let rtl = TextInput::new(rtl, &popups);
    let heading = |text| TextBlock::new(text, theme.body_text_style());
    let root = Column::new()
        .spacing(10.0)
        .push(heading("Selectable Markdown"))
        .push(markdown)
        .push(heading(EDITOR))
        .push(Flexible::new(field).grow(1.0))
        .push(heading(RTL_EDITOR))
        .push(rtl);
    let menus = TextInputContextMenuLabelsHandle::new(TextInputContextMenuLabels {
        undo: "Undo".into(),
        redo: "Redo".into(),
        cut: "Cut".into(),
        copy: "Copy".into(),
        paste: "Paste".into(),
        delete: "Delete".into(),
        select_all: "Select all".into(),
    });
    run_application(
        Example { root, open: true },
        menus,
        LiveAppearance::new(theme).reader(),
        queue,
    )
}
