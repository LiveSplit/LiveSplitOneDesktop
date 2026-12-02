//! Public widget construction using the application's popup queue. The queue
//! lends its weak overlay endpoint once when the control is built. Controls
//! then publish typed requests directly throughout their mounted lifetime.

use crate::{
    PopupCommandProducer, PopupSourceId, RichClipboard, TextClipboard, Window,
    text::markdown::Document,
    widgets::{
        ColorPicker, ColorPickerHandle, ColorPickerLabels, ColorPickerStyle, ContextMenuTrigger,
        Dropdown, DropdownHandle, DropdownStyle, Link, LinkMenuLabels, Markdown,
        MarkdownImageHandle, MarkdownLabels, MarkdownStyle, PopupMenuHandle, RetainedTextInput,
        SurfaceStyle, TextInput, TextInputChrome, TextInputHandle, Tooltip, TooltipStyle, Widget,
    },
};
use std::{rc::Rc, sync::Arc};

impl<T> Link<T> {
    /// Give a navigable link an address to copy. A link-styled local command
    /// such as Retry has no destination and keeps its ordinary activation.
    pub fn with_destination(
        self,
        address: impl Into<Rc<str>>,
        labels: LinkMenuLabels,
        popups: &PopupCommandProducer,
        clipboard: RichClipboard,
    ) -> Self {
        self.with_overlay_destination(address, labels, popups, clipboard)
    }
}

impl PopupMenuHandle {
    /// Open at the invocation point in the owner's logical coordinates.
    /// Keyboard and assistive invocations highlight the first enabled item.
    ///
    /// The entry point can also be retained as a callback with the original
    /// queue producer type, including by callers that never mount a widget.
    ///
    /// ```
    /// use livesplit_gui::{PopupCommandProducer, PopupSourceId, Window,
    ///     widgets::{ContextMenuTrigger, PopupMenuHandle}};
    /// let _open: fn(&PopupMenuHandle, &Window, PopupSourceId, ContextMenuTrigger,
    ///     f64, &PopupCommandProducer) -> bool = PopupMenuHandle::open_context_menu;
    /// ```
    pub fn open_context_menu(
        &self,
        window: &Window,
        source_id: PopupSourceId,
        trigger: ContextMenuTrigger,
        logical_width: f64,
        popups: &PopupCommandProducer,
    ) -> bool {
        self.open_overlay_context_menu(window, source_id, trigger, logical_width, popups)
    }
}

impl<Message> Tooltip<Message> {
    /// Captures supplied paint and timing data and owns the child through one box.
    /// Caller text conversion runs after boxing and before source identity allocation.
    /// Retains only a weak clone of the supplied UI-thread popup producer.
    pub fn new_with_style<W>(
        child: W,
        text: impl Into<String>,
        style: TooltipStyle,
        popups: &PopupCommandProducer,
    ) -> Self
    where
        W: Widget<Message> + 'static,
    {
        Self::with_overlay_style(child, text, style, popups)
    }
}

impl ColorPicker {
    /// Captures the supplied style; the caller chooses its appearance.
    /// The caller supplies localized label text. The constructor does not itself
    /// read or change the shared, live color model; label conversion may run caller code.
    /// Popup identity is allocated before that conversion, which runs last.
    /// Nested picker content uses the supplied weak UI-thread popup producer.
    /// `labels` name the popup's controls for assistive technology.
    pub fn new_with_style(
        handle: ColorPickerHandle,
        accessible_label: impl Into<String>,
        labels: Rc<ColorPickerLabels>,
        style: ColorPickerStyle,
        popups: &PopupCommandProducer,
    ) -> Self {
        Self::with_overlay_style(handle, accessible_label, labels, style, popups)
    }
}

impl Dropdown {
    /// Captures the supplied style; the caller chooses its appearance.
    /// The placeholder remains caller-provided UI text; popup identity is allocated
    /// after its conversion, so caller code runs before identity allocation.
    /// Retains only a weak clone of the supplied UI-thread popup producer.
    pub fn new_with_style(
        handle: DropdownHandle,
        placeholder: impl Into<String>,
        style: impl Into<SurfaceStyle<DropdownStyle>>,
        popups: &PopupCommandProducer,
    ) -> Self {
        Self::with_overlay_style(handle, placeholder, style, popups)
    }
}

impl<T: TextInputChrome> TextInput<T> {
    /// Reuse the mounted input when reconstructing its parent chrome.
    ///
    /// Build the replacement before dropping the old mount. Both must use the
    /// same model and popup producer, and only one mount may receive input or
    /// paint at a time. With no mounted view this has the same initialization
    /// behavior as `new`; the weak model cache cannot retain native resources.
    pub fn retained(
        model: TextInputHandle<T>,
        popups: &PopupCommandProducer,
    ) -> RetainedTextInput<T> {
        crate::widgets::controls::text_input::TextInput::retained_with_overlays(model, popups)
    }

    /// Mount a field that shares clipboard ownership with the rest of its
    /// application. Retained mounts must belong to the same editing session.
    pub fn retained_with_clipboard(
        model: TextInputHandle<T>,
        popups: &PopupCommandProducer,
        clipboard: &TextClipboard,
    ) -> RetainedTextInput<T> {
        crate::widgets::controls::text_input::TextInput::retained_with_overlay_clipboard(
            model, popups, clipboard,
        )
    }

    /// Initialize editing state for this model and retain a weak popup producer.
    /// Controller/model callbacks keep their construction order; context menus and
    /// suggestions cannot select an unrelated runtime from ambient state.
    pub fn new(model: TextInputHandle<T>, popups: &PopupCommandProducer) -> Self {
        let view = crate::widgets::controls::text_input::TextInput::with_overlays(model, popups);
        #[cfg(win32_backend)]
        let view = Self::from_view(std::rc::Rc::new(std::cell::RefCell::new(view)));
        view
    }

    /// Create a field using the clipboard retained by its caller.
    pub fn with_clipboard(
        model: TextInputHandle<T>,
        popups: &PopupCommandProducer,
        clipboard: &TextClipboard,
    ) -> Self {
        let view = crate::widgets::controls::text_input::TextInput::with_overlay_clipboard(
            model, popups, clipboard,
        );
        #[cfg(win32_backend)]
        let view = Self::from_view(std::rc::Rc::new(std::cell::RefCell::new(view)));
        view
    }
}

impl<T: Clone + 'static> Markdown<T> {
    /// Link actions are captured once at construction. The target has already
    /// been resolved/validated by Document::resolve_urls; labels remain authored.
    pub fn new(
        document: Arc<Document>,
        images: MarkdownImageHandle,
        style: MarkdownStyle,
        popups: &PopupCommandProducer,
        labels: MarkdownLabels,
        clipboard: RichClipboard,
        link_action: impl FnMut(&str, &str) -> T,
    ) -> Self {
        Self::with_overlays(
            document,
            images,
            style,
            popups,
            labels,
            clipboard,
            link_action,
        )
    }
}
