//! Applies visible native textbox bodies to an existing retained window.
//!
//! Native text views stay attached through focus changes. The runner alone
//! transfers the input-method lease and applies committed changes. This host
//! owns clipping, layout and teardown, never application draft or focus policy.

mod clip;
mod editor;
mod field;
mod font;
mod secure;

use crate::{
    GuiResult, WakeHandle,
    platform::{
        backend::NativeWindow,
        os::macos::{
            scrollers,
            text_editor::{
                clip::Clip,
                editor::Editor,
                font::{Face, with_tabular_numbers},
            },
            view::frame_in,
        },
    },
    text::editor::{
        NumberSpacing,
        editing::Token,
        native::{Activity, Candidate, Edit, Geometry, Value},
    },
};
use objc2::{MainThreadMarker, rc::Retained};
use objc2_app_kit::{NSFont, NSView};
use objc2_foundation::{NSRange, NSString};
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, VecDeque},
    io,
    rc::Rc,
};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

pub(crate) const SUPPORTED: bool = true;

type FieldId = *const Cell<Activity>;

#[derive(Default)]
pub(crate) struct Host {
    views: HashMap<FieldId, Mounted>,
    // A successful drop changes the source after focus has moved to the
    // destination. Publish that second edit on the same window's input queue.
    drag_edits: Rc<RefCell<VecDeque<Edit>>>,
    editing: Option<FieldId>,
    generation: u64,
    // Decode the bundled Skia face once for this native window, without global
    // registration. Each point size is reused across visible textbox bodies.
    face: Option<Face>,
    fonts: HashMap<(u32, &'static [&'static str], NumberSpacing), Retained<NSFont>>,
}

impl Host {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn present(
        &mut self,
        window: &NativeWindow,
        wake: &WakeHandle,
        projections: &[Candidate],
    ) -> GuiResult<bool> {
        self.generation = self.generation.wrapping_add(1);
        let generation = self.generation;
        let mut attached = false;

        for candidate in projections {
            let key = Rc::as_ptr(&candidate.activity);
            // Revealing or hiding a secret switches between the plain and the
            // secure control; the next lease attaches to the new one.
            if self
                .views
                .get(&key)
                .is_some_and(|view| view.editor.is_secure() != candidate.geometry.secret)
            {
                if self.editing == Some(key) {
                    self.detach();
                }
                self.views.remove(&key);
            }
            if self.editing != Some(key)
                && !candidate
                    .geometry
                    .text
                    .intersects(candidate.geometry.viewport)
            {
                continue;
            }
            attached |= self.attach(window, candidate, wake)?;
            let font = self.font(candidate.geometry)?;
            if let Some(view) = self.views.get_mut(&key) {
                view.generation = generation;
                view.configure(candidate.geometry, &font);
                view.sync_value(candidate);
            }
        }

        // Preserve the active input client through offscreen scroll. Passive
        // views retire as soon as their rendered projection is no longer present.
        self.views
            .retain(|key, view| view.generation == generation || self.editing == Some(*key));
        Ok(attached)
    }

    fn font(&mut self, geometry: Geometry) -> GuiResult<Retained<NSFont>> {
        let key = (
            geometry.font_size.to_bits(),
            geometry.fonts,
            geometry.number_spacing,
        );
        if let Some(font) = self.fonts.get(&key) {
            return Ok(font.clone());
        }

        let size = f64::from(geometry.font_size);
        let mut font = None;
        for family in geometry.fonts {
            font = if *family == crate::appearance::theme::FONT_FAMILIES[0] {
                if self.face.is_none() {
                    self.face = Some(Face::new()?);
                }
                self.face
                    .as_ref()
                    .map(|face| face.at(geometry.font_size))
                    .transpose()?
            } else {
                NSFont::fontWithName_size(&NSString::from_str(family), size)
            };
            if font.is_some() {
                break;
            }
        }
        let font = font.unwrap_or_else(|| NSFont::systemFontOfSize(size));
        let font = match geometry.number_spacing {
            NumberSpacing::Proportional => font,
            NumberSpacing::Tabular => with_tabular_numbers(&font),
        };
        self.fonts.insert(key, font.clone());
        Ok(font)
    }

    fn attach(
        &mut self,
        window: &NativeWindow,
        candidate: &Candidate,
        wake: &WakeHandle,
    ) -> GuiResult<bool> {
        let key = Rc::as_ptr(&candidate.activity);
        if self.views.contains_key(&key) {
            return Ok(false);
        }
        let font = self.font(candidate.geometry)?;
        if let Some(view) = Mounted::new(window, candidate, wake, &font, self.drag_edits.clone())? {
            self.views.insert(key, view);
            return Ok(true);
        }
        Ok(false)
    }

    pub(crate) fn sync(
        &mut self,
        window: &NativeWindow,
        target: &Token,
        candidate: &Candidate,
        wake: &WakeHandle,
    ) -> GuiResult<bool> {
        let key = Rc::as_ptr(&candidate.activity);
        let font = self.font(candidate.geometry)?;
        if self.editing == Some(key)
            && let Some(view) = self.views.get_mut(&key)
            && view
                .editor
                .target()
                .is_some_and(|current| current.matches(target))
        {
            view.configure(candidate.geometry, &font);
            if !view.ensure_editor() {
                return Ok(false);
            }
            view.sync_value(candidate);
            return Ok(true);
        }

        self.detach();
        self.attach(window, candidate, wake)?;
        if let Some(view) = self.views.get_mut(&key) {
            view.configure(candidate.geometry, &font);
            view.sync_value(candidate);
            if view.begin_editing(target, candidate) {
                self.editing = Some(key);
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub(crate) fn detach(&mut self) {
        if let Some(key) = self.editing.take()
            && let Some(view) = self.views.get_mut(&key)
        {
            view.end_editing();
        }
    }

    fn editor(&self) -> Option<&Mounted> {
        self.views.get(&self.editing?)
    }

    pub(crate) fn finish_composition(&self) {
        if let Some(mounted) = self.editor()
            && mounted.editor.has_marked_text()
        {
            // Commit before a retained pointer press invalidates this lease.
            mounted.editor.finish_composition();
        }
    }

    pub(crate) fn pending(&self) -> bool {
        !self.drag_edits.borrow().is_empty()
            || self
                .editor()
                .is_some_and(|mounted| mounted.editor.pending())
    }

    pub(crate) fn drain(&self) -> Option<Edit> {
        self.drain_focused()
            .or_else(|| self.drag_edits.borrow_mut().pop_front())
    }

    fn drain_focused(&self) -> Option<Edit> {
        let mounted = self.editor()?;
        if !mounted.editor.pending() {
            return None;
        }
        let activity = Activity::attached(mounted.editor.has_marked_text());
        let previous = mounted.activity.replace(activity);
        let mut edit = mounted.editor.drain()?;
        // The widget hides its placeholder and suggestion preview while a
        // composition is in progress, so ending or starting one must repaint
        // even when the committed value stays the same (for example a
        // composition cancelled in an empty field).
        edit.composition_changed = previous.is_composing() != activity.is_composing();
        Some(edit)
    }

    pub(crate) fn active(&self) -> bool {
        self.editing.is_some()
    }
}

struct Mounted {
    root: Retained<NSView>,
    clip: Retained<Clip>,
    editor: Editor,
    activity: Rc<Cell<Activity>>,
    geometry: Option<Geometry>,
    seed: Rc<Value>,
    // The field's history reset count the native undo history belongs to.
    history: u64,
    generation: u64,
}

impl Mounted {
    fn new(
        window: &NativeWindow,
        candidate: &Candidate,
        wake: &WakeHandle,
        font: &NSFont,
        drag_edits: Rc<RefCell<VecDeque<Edit>>>,
    ) -> GuiResult<Option<Self>> {
        let Some(mtm) = MainThreadMarker::new() else {
            return Err(io::Error::other("AppKit editing requires the main thread").into());
        };
        let RawWindowHandle::AppKit(handle) = window.window_handle()?.as_raw() else {
            return Ok(None);
        };
        // SAFETY: Retain the AppKit view on its owning thread while Winit is
        // alive. The host tears down these children before dropping its window.
        let Some(root) = (unsafe { Retained::retain(handle.ns_view.cast::<NSView>().as_ptr()) })
        else {
            return Ok(None);
        };
        let editor = Editor::new(
            mtm,
            wake.clone(),
            candidate.geometry.secret,
            candidate.keys,
            &candidate.seed.text,
        );
        let clip = Clip::new(
            mtm,
            &root,
            candidate.activity.clone(),
            editor.control(),
            drag_edits,
        );
        clip.addSubview(editor.view());
        scrollers::add_content_view(&root, &clip);
        let mut mounted = Self {
            root,
            clip,
            editor,
            activity: candidate.activity.clone(),
            geometry: None,
            seed: candidate.seed.clone(),
            history: candidate.history,
            generation: 0,
        };
        mounted.configure(candidate.geometry, font);
        mounted.activity.set(Activity::IDLE);
        Ok(Some(mounted))
    }

    fn begin_editing(&mut self, target: &Token, candidate: &Candidate) -> bool {
        let Some(window) = self
            .root
            .window()
            .filter(|window| self.activity.get().can_begin_editing(window.isKeyWindow()))
        else {
            return false;
        };

        self.editor.begin(target);
        if !self.editor.make_first_responder(&window) {
            self.editor.end();
            return false;
        }

        let selection = &candidate.seed.selection;
        self.editor
            .select(NSRange::new(selection.start, selection.len()));
        self.activity.set(Activity::attached(false));
        self.clip.accept_idle_drops(false);
        true
    }

    fn ensure_editor(&self) -> bool {
        self.root.window().is_some_and(|window| {
            !window.isKeyWindow()
                || self.editor.is_first_responder(&window)
                || self.editor.make_first_responder(&window)
        })
    }

    fn end_editing(&self) {
        // An auxiliary panel may already have selected another responder.
        if let Some(window) = self.root.window()
            && self.editor.is_first_responder(&window)
        {
            window.makeFirstResponder(Some(&self.root));
        }
        self.editor.end();
        self.activity.set(Activity::IDLE);
        self.clip.accept_idle_drops(true);
    }

    fn sync_value(&mut self, candidate: &Candidate) {
        self.editor.set_keys(candidate.keys);

        // A deliberate reset (an application replacing the value, such as a
        // workflow loading new data) wins over anything the native editor
        // still holds. Without this, a reset that arrives during a composition
        // would be skipped below, and the composition's later commit would be
        // projected over the application's replacement.
        let reset_history = self.history != candidate.history;
        if reset_history {
            // Cancelling publishes, so the next drain records the ended
            // composition and repaints the widget's placeholder and preview.
            self.editor.cancel_composition();
        } else if Rc::ptr_eq(&self.seed, &candidate.seed)
            || self.editor.has_marked_text()
            || self.editor.has_uncommitted_value()
        {
            // An unprojected native edit is newer than the widget snapshot.
            return;
        }

        // A pending native value needs no explicit discarding: the binding
        // reads the control's text and selection only when it is drained, so
        // after the replacement below it can only echo the new seed.
        self.seed = candidate.seed.clone();
        self.history = candidate.history;
        let wanted = NSString::from_str(&self.seed.text);
        let current = self.editor.text();
        if current != wanted {
            if self.activity.get().is_editing() {
                self.editor
                    .replace(&self.seed.text, NSRange::new(0, current.length()));
            } else {
                self.editor.set_text(&wanted);
            }
        }
        if self.activity.get().is_editing() {
            let selection = &self.seed.selection;
            let range = NSRange::new(selection.start, selection.len());
            if self
                .editor
                .selected_range()
                .is_some_and(|current| current != range)
            {
                self.editor.select(range);
            }
        }
        if reset_history {
            self.editor.clear_history();
        }
    }

    fn configure(&mut self, geometry: Geometry, font: &NSFont) {
        if self.geometry == Some(geometry) {
            return;
        }
        if self.geometry.is_none_or(|old| {
            old.font_size != geometry.font_size
                || old.fonts != geometry.fonts
                || old.number_spacing != geometry.number_spacing
        }) {
            self.editor.set_font(font);
        }
        if self
            .geometry
            .is_none_or(|old| old.color != geometry.color || old.caret != geometry.caret)
        {
            self.editor.set_color(geometry.color, geometry.caret);
        }
        // Alignment first: the multi-line paragraph style carries it along.
        if self
            .geometry
            .is_none_or(|old| old.alignment != geometry.alignment)
        {
            self.editor.set_alignment(geometry.alignment);
        }
        if self.geometry.is_none_or(|old| {
            old.multiline != geometry.multiline || old.line_height != geometry.line_height
        }) {
            self.editor
                .set_multiline(geometry.multiline, geometry.line_height);
        }

        let mut visible = geometry.text;
        if !visible.intersect(geometry.viewport) {
            visible = crate::graphics::Rect::default();
        }
        self.clip.setFrame(frame_in(&self.root, visible));
        let mut pointer = geometry.pointer;
        if !pointer.intersect(geometry.viewport) {
            pointer = crate::graphics::Rect::default();
        }
        self.clip.set_pointer(
            frame_in(&self.root, pointer),
            geometry.status.map(|rect| frame_in(&self.root, rect)),
        );
        self.editor.layout(geometry, visible, font);
        self.geometry = Some(geometry);
    }
}

impl Drop for Mounted {
    fn drop(&mut self) {
        if self.activity.get().is_editing() {
            self.end_editing();
        }
        self.editor.retire();
        self.clip.removeFromSuperview();
        self.activity.set(Activity::IDLE);
    }
}
