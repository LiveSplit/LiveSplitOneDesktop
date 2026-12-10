//! Owns one AppKit text system per read-only rich document. All calls and
//! callbacks run on the main thread. The window lends its view only while
//! mounted. Link callbacks queue indices for ordinary widget dispatch.

use crate::{
    GuiResult, WakeHandle,
    appearance::styles::{Insets, MarkdownStyle},
    diagnostics,
    graphics::{
        Paint, Rect,
        icons::{
            EXTERNAL_LINK_ICON, LINK_ICON,
            geometry::IconGeometry,
            model::{IconDefinition, IconPaintStyle},
        },
        paint::{Cap, Join, Style},
        surfaces,
        text::TextDirection,
    },
    host::document::Surface,
    platform::os::macos::{
        font::Face,
        scrollers,
        view::{color, frame_in},
    },
    text::markdown::{Block, Format, Kind, parse_web_url},
};
use block2::RcBlock;
use objc2::{MainThreadMarker, msg_send, rc::Retained, runtime::Bool};
use objc2_app_kit::{NSFont, NSTextView, NSView};
use objc2_foundation::{NSData, NSNumber, NSPoint, NSRect, NSSize, NSString, NSURL};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    rc::Rc,
    time::Instant,
};

unsafe extern "C" {
    fn LSOCreateDocument(label: &NSString) -> *mut NSView;
}

#[derive(Default)]
struct Notifications {
    links: RefCell<VecDeque<usize>>,
    dirty: Cell<Option<Instant>>,
    wake: RefCell<Option<WakeHandle>>,
}

impl Notifications {
    fn changed(&self) {
        if self.dirty.get().is_none() {
            self.dirty.set(Some(Instant::now()));
            let wake = self.wake.borrow().clone();
            if let Some(wake) = wake {
                wake.wake();
            }
        }
    }
}

/// An accepted URL in the form AppKit will publish to accessibility and Copy.
pub(crate) struct Link(Retained<NSURL>);

impl Link {
    pub(crate) fn new(target: &str) -> Option<Self> {
        // Older NSURL parsers require an ASCII URL. Canonicalizing here also
        // lets the widget allocate an action index only if this link exists.
        let url = parse_web_url(target, None)?;
        NSURL::URLWithString(&NSString::from_str(url.as_str())).map(Self)
    }
}

pub(crate) struct Body {
    view: Retained<NSView>,
    reading_order: Retained<NSView>,
    text: Retained<NSTextView>,
    events: Rc<Notifications>,
}

// AppKit tints template images itself. Rasterize the shared catalog at double
// density once per document so the native menu can use it at either scale.
fn link_menu_png(definition: &IconDefinition) -> Option<Vec<u8>> {
    const PIXELS: i32 = 32; // A 16-point native menu image at Retina resolution.
    const STROKE: f32 = 2.0; // Lucide stroke width in the authored view box.
    let geometry = IconGeometry::from_definition(definition)
        .expect("built-in link menu icons must have valid geometry");
    let mut surface = surfaces::raster_n32_premul((PIXELS, PIXELS))?;
    let canvas = surface.canvas();
    let bounds = geometry.view_box();
    canvas.scale((PIXELS as f32 / bounds.width, PIXELS as f32 / bounds.height));
    canvas.translate((-bounds.min_x, -bounds.min_y));
    let mut paint = Paint::default();
    paint
        .set_anti_alias(true)
        .set_stroke_width(STROKE)
        .set_stroke_cap(Cap::Round)
        .set_stroke_join(Join::Round);
    for element in geometry.elements() {
        paint.set_style(match element.style {
            IconPaintStyle::Stroke => Style::Stroke,
            IconPaintStyle::Fill => Style::Fill,
        });
        canvas.draw_path(&element.path, &paint);
    }

    surface.image_snapshot().encode_png()
}

impl Body {
    pub(crate) fn set_menu_labels(&self, open: &str, address: &str, copy: &str, select_all: &str) {
        let [open_icon, address_icon] = [&EXTERNAL_LINK_ICON, &LINK_ICON]
            .map(|icon| link_menu_png(icon).map(|png| NSData::with_bytes(&png)));
        if open_icon.is_none() || address_icon.is_none() {
            diagnostics::report(format_args!("Cannot render document link menu artwork"));
        }

        // SAFETY: LSODocument copies the labels and decodes the two optional
        // image buffers synchronously on the main thread.
        unsafe {
            let _: () = msg_send![&*self.view, setOpenLabel: &*NSString::from_str(open),
                address: &*NSString::from_str(address), copy: &*NSString::from_str(copy),
                selectAll: &*NSString::from_str(select_all),
                openIcon: open_icon.as_deref(), addressIcon: address_icon.as_deref()];
        }
    }

    pub(crate) fn new(label: &str) -> Option<Self> {
        MainThreadMarker::new()?;
        // SAFETY: The factory in view.m returns a +1 LSODocument. Its text
        // property is a persistent NSTextView. The blocks retain only the
        // notification state, so neither the widget nor its view forms a cycle.
        unsafe {
            let view = Retained::from_raw(LSOCreateDocument(&NSString::from_str(label)))?;
            let text = msg_send![&*view, text];
            let reading_order = msg_send![&*view, readingOrder];
            let events = Rc::<Notifications>::default();
            let on_link = events.clone();
            let link = RcBlock::new(move |index: usize| {
                on_link.links.borrow_mut().push_back(index);
                on_link.changed();
            });
            let on_change = events.clone();
            let change = RcBlock::new(move || on_change.changed());
            let _: () = msg_send![&*view, setActivateLink: &*link];
            let _: () = msg_send![&*view, setDocumentChanged: &*change];
            Some(Self {
                view,
                reading_order,
                text,
                events,
            })
        }
    }

    pub(crate) fn begin(&self, style: &MarkdownStyle) {
        let font = Face::new()
            .and_then(|face| face.at(style.body.font_size))
            .unwrap_or_else(|error| {
                crate::diagnostics::report(format_args!("Cannot load document font: {error}"));
                NSFont::systemFontOfSize(f64::from(style.body.font_size))
            });
        // SAFETY: The LSODocument owns the attributed storage and retains
        // these styles. All floating point arguments to its selectors are doubles.
        unsafe {
            let _: () = msg_send![
                &*self.view,
                beginBody: &*font,
                foreground: &*color(style.body.color),
                link: &*color(style.link.colors.text),
                background: &*color(style.code_background),
                border: &*color(style.border),
                spacing: f64::from(style.block_spacing),
                padding: f64::from(MarkdownStyle::BLOCK_PADDING),
                ruleThickness: f64::from(MarkdownStyle::RULE_THICKNESS),
                imageHeight: f64::from(style.image_max_height)
            ];
        }
    }

    pub(crate) fn paragraph(
        &self,
        block: &Block,
        style: &MarkdownStyle,
        direction: TextDirection,
        insets: Insets,
        section_left: f32,
    ) {
        let (row, column, columns) = match block.kind {
            Kind::TableCell {
                row,
                column,
                columns,
                ..
            } => (row as isize, column, columns),
            _ => (-1, 0, 0),
        };
        let heading = match block.kind {
            Kind::Heading(n) => usize::from(n.clamp(1, 6)),
            _ => 0,
        };
        let size = match block.kind {
            Kind::Heading(n) => style.heading_sizes[usize::from(n.clamp(1, 6) - 1)],
            _ => style.body.font_size,
        };
        let (leading, trailing) = match direction {
            TextDirection::LTR => (insets.left, insets.right),
            TextDirection::RTL => (insets.right, insets.left),
        };
        let bold = style.body.bold_hint
            || matches!(
                block.kind,
                Kind::Heading(_) | Kind::TableCell { header: true, .. }
            );
        // SAFETY: Table coordinates come from the parsed block; -1 selects
        // ordinary paragraph layout. The view copies each new paragraph style.
        unsafe {
            let _: () = msg_send![
                &*self.view,
                beginParagraph: f64::from(size),
                leading: f64::from(leading),
                trailing: f64::from(trailing),
                sectionLeft: f64::from(section_left),
                rtl: Bool::new(direction == TextDirection::RTL),
                bold: Bool::new(bold),
                code: Bool::new(block.kind == Kind::Code),
                row: row,
                column: column,
                columns: columns,
                heading: heading
            ];
            if let Some(marker) = &block.marker {
                let _: () = msg_send![
                    &*self.view,
                    appendMarker: &*NSString::from_str(marker),
                    gap: f64::from(style.marker_gap)
                ];
            }
        }
    }

    pub(crate) fn append(
        &self,
        value: &str,
        format: &Format,
        picture: bool,
        link: Option<(usize, &Link)>,
        help: &str,
    ) {
        // These bits mirror the attributed-string traits in view.m.
        let flags = usize::from(format.bold)
            | (usize::from(format.italic) << 1)
            | (usize::from(format.code) << 2)
            | (usize::from(format.strike) << 3);
        let url = link.map(|(_, url)| &*url.0);
        // SAFETY: All objects are live through the call. TextKit copies the
        // text and retains any URL and tooltip as attributed string values.
        unsafe {
            let _: () = msg_send![
                &*self.view,
                appendText: &*NSString::from_str(value),
                flags: flags,
                picture: Bool::new(picture),
                link: url,
                index: link.map_or(0, |(i, _)| i),
                help: &*NSString::from_str(help)
            ];
        }
    }

    pub(crate) fn finish(&self) {
        // SAFETY: Called after one matched begin, with the entire document installed.
        unsafe {
            let _: () = msg_send![&*self.view, endBody];
        }
    }

    pub(crate) fn divider(&self) {
        // SAFETY: Adds a native border to the paragraph just opened.
        unsafe {
            let _: () = msg_send![&*self.view, appendDivider];
        }
    }

    pub(crate) fn has_text(&self) -> bool {
        // SAFETY: This text storage belongs to our main-thread text view.
        unsafe { self.text.textStorage() }.is_some_and(|s| s.length() > 0)
    }

    pub(crate) fn set_image(&self, index: usize, png: Option<&[u8]>) {
        let data = png.map(NSData::with_bytes);
        // SAFETY: The widget assigns one index per picture in insertion order.
        unsafe {
            let _: () = msg_send![&*self.view, setPicture: index, data: data.as_deref()];
        }
    }

    pub(crate) fn height(&self, width: f32) -> f32 {
        // SAFETY: This selector returns the measured height in AppKit points.
        let height: f64 = unsafe { msg_send![&*self.view, measureWidth: f64::from(width)] };
        height as f32
    }

    pub(crate) fn deadline(&self) -> Option<Instant> {
        self.events.dirty.get()
    }

    pub(crate) fn take_link(&self) -> Option<usize> {
        let mut links = self.events.links.borrow_mut();
        let link = links.pop_front();
        if links.is_empty() {
            self.events.dirty.set(None);
        }
        link
    }

    pub(crate) fn focused(&self) -> bool {
        // SAFETY: The returned BOOL compares the text with its window's responder.
        unsafe { msg_send![&*self.view, documentFocused] }
    }

    pub(crate) fn clear_focus(&self) {
        // SAFETY: The view releases focus only while its text is the responder.
        unsafe {
            let _: () = msg_send![&*self.view, releaseDocumentFocus];
        }
    }

    pub(crate) fn focused_link(&self) -> Option<usize> {
        // SAFETY: LSODocumentText stores an NSNumber only while the link's
        // full range is selected. AppKit clears it when that selection changes.
        let link: Option<Retained<NSNumber>> = unsafe { msg_send![&*self.text, keyboardLink] };
        link.map(|index| index.as_usize())
    }

    pub(crate) fn focus_link(&self, index: usize) -> bool {
        // SAFETY: focusLink: checks the index before changing the responder.
        unsafe { msg_send![&*self.view, focusLink: index] }
    }

    pub(crate) fn selection(&self) -> bool {
        // SAFETY: The BOOL is updated from all of the view's selected ranges.
        unsafe { msg_send![&*self.view, hasSelection] }
    }

    pub(crate) fn take_reveal(&self) -> Option<Rect> {
        // SAFETY: takeReveal returns an NSRect in the text view's flipped
        // coordinates. An empty height indicates no pending keyboard reveal.
        let rect: NSRect = unsafe { msg_send![&*self.view, takeReveal] };
        (rect.size.height > 0.0).then(|| {
            Rect::from_xywh(
                rect.origin.x as f32,
                rect.origin.y as f32,
                (rect.size.width as f32).max(1.0),
                rect.size.height as f32,
            )
        })
    }

    pub(crate) fn copy(&self) {
        // SAFETY: A nil sender is valid for this standard responder action.
        unsafe { self.text.copy(None) };
    }

    pub(crate) fn select_all(&self) {
        // SAFETY: A nil sender is valid for this standard responder action.
        unsafe { self.text.selectAll(None) };
    }
}

impl Surface for Body {
    fn present(
        &self,
        parent: &dyn HasWindowHandle,
        wake: &WakeHandle,
        bounds: Rect,
        clip: Rect,
    ) -> GuiResult<()> {
        let RawWindowHandle::AppKit(handle) = parent.window_handle()?.as_raw() else {
            return Ok(());
        };
        // SAFETY: The window handle lends this NSView for the presentation.
        // Both views are main-thread confined and AppKit retains mounted children.
        let root = unsafe { handle.ns_view.cast::<NSView>().as_ref() };
        // Winit installs its rendering view inside a plain content view.
        // AccessKit owns the rendering view's accessibilityChildren. A sibling
        // is discovered normally by AppKit and exposes the real selected ranges.
        // SAFETY: AppKit changes both parent relationships on this same thread.
        let container = unsafe { root.superview() }
            .ok_or_else(|| std::io::Error::other("missing document container"))?;
        if unsafe { self.view.superview() }.as_deref() != Some(root) {
            scrollers::add_content_view(root, &self.view);
            container.addSubview(&self.reading_order);
            // SAFETY: LSODocument keeps a weak reference for forwarding wheel and Tab.
            unsafe {
                let _: () = msg_send![&*self.view, setInputHost: root];
            }
            self.events.wake.replace(Some(wake.clone()));
        }
        let frame = frame_in(root, clip);
        let accessible_frame = root.convertRect_toView(frame, Some(&container));
        if self.reading_order.frame() != accessible_frame {
            self.reading_order.setFrame(accessible_frame);
        }
        let text = NSRect::new(
            NSPoint::new(
                (bounds.left - clip.left).into(),
                (bounds.top - clip.top).into(),
            ),
            NSSize::new(bounds.width().into(), bounds.height().into()),
        );
        if self.view.frame() != frame {
            self.view.setFrame(frame);
        }
        if self.text.frame() != text {
            self.text.setFrame(text);
        }
        Ok(())
    }

    fn detach(&self) {
        self.events.wake.take();
        // SAFETY: The LSODocument restores its window's responder before
        // removing both AppKit views. Repeated detachment is harmless.
        unsafe {
            let _: () = msg_send![&*self.view, detachFromHost];
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::graphics::icons::{EXTERNAL_LINK_ICON, LINK_ICON};
    use std::{
        env, fs,
        path::Path,
        process::{self, Command},
    };

    #[test]
    fn native_links_share_the_web_url_policy_and_encode_non_ascii_paths() {
        let link = super::Link::new("https://example.org/café").unwrap();
        assert_eq!(
            link.0.absoluteString().unwrap().to_string(),
            "https://example.org/caf%C3%A9"
        );
        assert!(super::Link::new("file:///example").is_none());
    }

    #[test]
    #[ignore = "opens a disposable AppKit window and requires the macOS SDK"]
    fn native_document_matches_stock_drag_selection_and_copy() {
        // libtest runs tests on worker threads. A child process gives TextKit
        // the AppKit main thread and keeps both pasteboards and input isolated.
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/appkit/document.m");
        let executable = env::temp_dir().join(format!("livesplit-document-test-{}", process::id()));
        assert!(
            Command::new("xcrun")
                .args([
                    "clang",
                    "-fobjc-arc",
                    "-framework",
                    "AppKit",
                    "-framework",
                    "CoreText"
                ])
                .arg(fixture)
                .arg("-o")
                .arg(&executable)
                .status()
                .unwrap()
                .success()
        );
        let font = executable.with_extension("ttf");
        fs::write(&font, livesplit_core::rendering::TEXT_FONT).unwrap();
        let icons = ["open.png", "address.png"].map(|name| executable.with_extension(name));
        for (path, icon) in icons.iter().zip([&EXTERNAL_LINK_ICON, &LINK_ICON]) {
            fs::write(path, super::link_menu_png(icon).unwrap()).unwrap();
        }

        let results = ["stock", "desktop"].map(|mode| {
            Command::new(&executable)
                .arg(mode)
                .arg(&font)
                .args(&icons)
                .output()
                .unwrap()
        });
        fs::remove_file(font).unwrap();
        for path in icons {
            fs::remove_file(path).unwrap();
        }
        fs::remove_file(executable).unwrap();
        for result in results {
            assert!(
                result.status.success(),
                "{}",
                String::from_utf8_lossy(&result.stderr)
            );
        }
    }
}
