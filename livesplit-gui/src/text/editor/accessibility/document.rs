//! The readable document of one retained edit control. The editor owns
//! its text and the renderer owns shaping. Only an active accessibility tree
//! asks for runs. Cache character geometry across caret blinks by the editor
//! revision and the same paint inputs that invalidate TSF range rectangles.

use crate::{
    AccessibilityBuilder,
    graphics::{Rect, text::Affinity},
    text::{
        accessible::{self, Glyph, PasswordMetrics, Run},
        boundaries::utf8_to_utf16,
        editor::{
            RangeLayout, TextInput, TextInputLayout, accessibility::FieldDocument,
            field::PASSWORD_MASK,
        },
        paragraph::Paragraph,
    },
};
use accesskit::{Action, Node, NodeId, TextPosition, TextSelection};
use std::{
    borrow::Cow,
    cell::{OnceCell, RefCell},
    rc::{Rc, Weak},
};

/// Revisions are local to a TextInput. A caller can install a new value with
/// the same revision in an existing view. Keep the identity with the model so
/// its predecessor's text and paint never become part of the new document.
/// One shared allocation on first paint or accessibility use is sufficient
/// for all views of this field. A retired view holds only a weak reference.
#[derive(Default)]
pub(crate) struct DocumentOwner(OnceCell<Rc<()>>);

impl DocumentOwner {
    fn matches(&self, stamp: &Weak<()>) -> bool {
        self.0
            .get()
            .is_some_and(|id| std::ptr::eq(Rc::as_ptr(id), stamp.as_ptr()))
    }

    fn stamp(&self) -> Weak<()> {
        Rc::downgrade(self.0.get_or_init(Rc::default))
    }
}

/// The body records the revision it actually painted. A publication between an
/// edit and its first paint can report the new text but cannot reuse old boxes.
#[derive(Default)]
pub(crate) struct EditorDocument {
    painted_owner: Weak<()>,
    painted_revision: u64,
    cache: RefCell<Option<Box<Cached>>>,
}

#[derive(Default)]
struct Cached {
    showing_mark: bool,
    owner: Weak<()>,
    revision: u64,
    layout: Option<RangeLayout>,
    runs: Vec<Run>,
    epoch: usize,
    ids: Vec<NodeId>,
    glyphs: Vec<Glyph>,
}

impl Cached {
    /// Address a model offset in the published runs, preserving the visual
    /// side of a wrap even when both endpoints have the same logical offset.
    fn position(&self, input: &TextInput, byte: usize, affinity: Affinity) -> TextPosition {
        let byte = if input.is_secret_masked() {
            utf8_to_utf16(input.text(), byte) * PASSWORD_MASK.len()
        } else {
            byte
        };
        let mut index = self
            .runs
            .partition_point(|r| r.bytes.end <= byte)
            .min(self.ids.len() - 1);
        if index > 0 && self.runs[index].bytes.start == byte {
            let previous = &self.runs[index - 1];
            let next = &self.runs[index];
            let visible = |run: &Run| run.node.bounds().is_some_and(|rect| rect.height() > 0.0);
            let upstream = if previous.line == next.line && visible(previous) != visible(next) {
                // Both positions lie on this viewport edge. The offscreen run
                // has empty bounds and cannot supply the insertion rectangle.
                visible(previous)
            } else {
                // Bidi boundaries and soft wraps have two visual positions.
                // Match the painter's affinity; a hard break starts a new line.
                affinity == Affinity::Upstream
                    && !previous.node.value().unwrap_or_default().ends_with('\n')
            };
            if upstream {
                index -= 1;
            }
        }
        let run = &self.runs[index];
        let mut end = run.bytes.start;
        let character_index = run
            .node
            .character_lengths()
            .iter()
            .take_while(|&&len| {
                end += usize::from(len);
                end <= byte
            })
            .count();
        TextPosition {
            node: self.ids[index],
            character_index,
        }
    }
}

impl FieldDocument for EditorDocument {
    fn forget_text(&self) {
        if let Some(data) = self.cache.borrow_mut().as_mut() {
            data.owner = Weak::new();
            data.runs.clear();
            data.ids.clear();
            data.glyphs.clear();
        }
    }

    fn painted(&mut self, owner: &DocumentOwner, revision: u64) {
        if !owner.matches(&self.painted_owner) {
            self.painted_owner = owner.stamp();
        }
        self.painted_revision = revision;
    }

    fn selection(
        &self,
        input: &TextInput,
        target: NodeId,
        selection: &TextSelection,
    ) -> Option<(usize, usize)> {
        if selection.anchor.node == target && selection.focus.node == target {
            return Some((
                selection.anchor.character_index,
                selection.focus.character_index,
            ));
        }
        let cache = self.cache.borrow();
        let data = cache.as_ref()?;
        if !input.document_owner.matches(&data.owner)
            || data.revision != input.revision()
            || data.showing_mark
            || input.has_active_preedit() && input.is_secret_masked()
        {
            return None;
        }
        let offset = |position: TextPosition| {
            let run = &data.runs[data.ids.iter().position(|id| *id == position.node)?];
            let prefix = run
                .node
                .character_lengths()
                .get(..position.character_index)?;
            let byte = run.bytes.start + prefix.iter().map(|len| usize::from(*len)).sum::<usize>();
            // set_accessibility_selection takes UTF-16 mask units for passwords.
            Some(if input.is_secret_masked() {
                byte / PASSWORD_MASK.len()
            } else {
                byte
            })
        };
        Some((offset(selection.anchor)?, offset(selection.focus)?))
    }

    fn append(
        &self,
        builder: &mut AccessibilityBuilder,
        path: &mut Vec<usize>,
        field: &mut Node,
        input: &TextInput,
        layout: Option<&TextInputLayout>,
        viewport: Option<Rect>,
    ) {
        if let Some(layout) = layout.filter(|_| input.document_owner.matches(&self.painted_owner)) {
            field.set_language(layout.format.language.as_ref());
            layout.format.font.apply(field);
            if layout.format.fill.a() != 0 {
                field.set_background_color(accessible::color(layout.format.fill));
            }
            field.set_text_align(layout.accessible_alignment(input.is_multiline(), 0));
        }
        let mark = input
            .composing_text()
            .filter(|_| builder.marked_text && !input.is_secret());
        // AT-SPI reads the committed buffer while the IME draws its preedit
        // over the selection. That paragraph has different character offsets.
        // Publish the committed selection immediately and resume reporting its
        // geometry as soon as the committed buffer is painted again.
        let hide_preedit =
            input.has_active_preedit() && (input.is_secret() || !builder.marked_text);
        let painted = layout
            .filter(|_| {
                !hide_preedit
                    && self.painted_revision == input.revision()
                    && input.document_owner.matches(&self.painted_owner)
            })
            .and_then(|layout| {
                let bounds = field.bounds()?;
                let bounds = Rect::from_ltrb(
                    bounds.x0 as f32,
                    bounds.y0 as f32,
                    bounds.x1 as f32,
                    bounds.y1 as f32,
                );
                let (paragraph, origin) = layout.document_paragraph(bounds)?;
                let mut clip = layout.text_bounds();
                if let Some(viewport) = viewport
                    && !clip.intersect(viewport)
                {
                    clip = Rect::new_empty();
                }
                Some((
                    layout.range_layout(input, viewport),
                    (paragraph, origin, clip),
                ))
            });
        let key = painted.map(|(key, _)| key);
        let mut cache = self.cache.borrow_mut();
        let data = cache.get_or_insert_with(Default::default);
        let owner_changed = !input.document_owner.matches(&data.owner);
        let edited = owner_changed
            || data.revision != input.revision()
            || data.showing_mark != mark.is_some();
        if edited || data.layout != key {
            if owner_changed {
                data.owner = input.document_owner.stamp();
            }
            let text = if mark.is_some() {
                Cow::Owned(input.display_text())
            } else {
                input.presentation_text(input.text())
            };
            data.showing_mark = mark.is_some();
            let shaping_changed = match (data.layout, key) {
                (Some(old), Some(new)) => !old.same_shaping(new),
                (None, None) => false,
                _ => true,
            };
            // Moving a viewport only translates and clips cached glyphs. In
            // particular, it must not issue a native layout query per grapheme
            // or re-run word segmentation on every scroll or window movement.
            if edited || shaping_changed {
                data.glyphs = measure(
                    input,
                    &text,
                    mark,
                    painted.map(|(_, (paragraph, _, _))| paragraph),
                );
            }
            let password = input.is_secret_masked().then(|| PasswordMetrics {
                line: layout
                    .and_then(TextInputLayout::ime_cursor_area)
                    .filter(|_| !input.is_multiline())
                    .map(|area| (area.position.y, area.position.y + area.size.1)),
            });
            let mut new_runs = accessible::placed_runs(
                &text,
                &data.glyphs,
                painted.map(|(_, (_, origin, clip))| (origin, clip)),
                password,
            );
            if input.is_multiline()
                && painted.is_some()
                && let Some(layout) = layout
            {
                for run in &mut new_runs {
                    run.node
                        .set_text_align(layout.accessible_alignment(true, run.line));
                }
            }
            // An empty SkParagraph can have no line metrics. Both renderers
            // already know the insertion point they positioned for the IME.
            if text.is_empty()
                && let Some((_, (_, _, clip))) = painted
                && let Some(area) = layout.and_then(TextInputLayout::ime_cursor_area)
            {
                let x = area.position.x;
                let top = area.position.y.max(clip.top);
                let bottom = (area.position.y + area.size.1).min(clip.bottom);
                let bounds = if x >= clip.left && x <= clip.right && top < bottom {
                    accesskit::Rect::new(x.into(), top.into(), x.into(), bottom.into())
                } else {
                    accesskit::Rect::ZERO
                };
                new_runs[0].node.set_bounds(bounds);
            }
            // Scrolling can translate all rectangles without changing which
            // characters a run-local selection addresses. Keep those IDs so
            // a queued client selection remains valid across that repaint.
            if edited
                || !new_runs
                    .iter()
                    .map(|run| &run.bytes)
                    .eq(data.runs.iter().map(|run| &run.bytes))
            {
                data.epoch = data.epoch.wrapping_add(1);
            }
            data.runs = new_runs;
            data.revision = input.revision();
            data.layout = key;
        }

        // A queued action must never reinterpret an old run index after an
        // edit or reflow. Retained UIA ranges have their own field-relative
        // bookmarks and acquire fresh run identities when used.
        const TEXT_RUNS: usize = usize::MAX - 1;
        path.extend([TEXT_RUNS, data.epoch]);
        let ids = builder.push_text_runs(
            path,
            data.runs.iter().map(|run| (run.node.clone(), run.line)),
        );
        path.truncate(path.len() - 2);
        data.ids.clone_from(&ids);
        let caret = if mark.is_some() {
            input.display_caret().unwrap_or(input.anchor())
        } else {
            input.caret()
        };
        let focus = data.position(input, caret, input.caret_affinity());
        let anchor = if mark.is_some() || input.anchor() == caret {
            focus
        } else {
            data.position(input, input.anchor(), Affinity::Downstream)
        };
        field.set_text_selection(TextSelection { anchor, focus });
        // A field's readable document owns its children. Inline buttons and
        // validation errors have sibling paths so they remain separate controls.
        debug_assert!(
            field.children().is_empty(),
            "the editable document owns its text runs"
        );
        field.set_children(ids);
        field.add_action(Action::SetTextSelection);
    }
}

fn measure(
    input: &TextInput,
    text: &str,
    mark: Option<&str>,
    paragraph: Option<&Paragraph>,
) -> Vec<Glyph> {
    // Segment across the three editing spans separately. A combining mark can
    // itself be a composition after an already committed base character.
    let spans = if let Some(mark) = mark {
        let mark_start = input.selection_range().start;
        let mark_end = mark_start + mark.len();
        [
            &text[..mark_start],
            &text[mark_start..mark_end],
            &text[mark_end..],
        ]
    } else {
        [text, "", ""]
    };
    accessible::measure(text, spans, paragraph)
}

#[cfg(test)]
mod tests {
    use crate::{
        AccessibilityBuilder,
        accessibility::{DocumentOptions, rect_to_accesskit},
        graphics::Rect,
        text::{
            editor::{
                TextInput,
                accessibility::{EditableField, EditorDocument, FieldDocument, document::measure},
                test_layout,
            },
            paragraph::{self, CaretPosition},
        },
    };

    use accesskit::{Node, Role, TextAlign};

    #[test]
    fn document_runs_report_the_alignment_of_their_painted_paragraph() {
        let mut input = TextInput::new("abc\nאבג 123".into(), true);
        let layout = test_layout(&mut input);
        let mut document = EditorDocument::default();
        document.painted(&input.document_owner, input.revision());
        let bounds = Rect::from_wh(320.0, 80.0);
        let mut builder = AccessibilityBuilder::new("", bounds);
        let mut field = Node::new(Role::MultilineTextInput);
        field.set_bounds(rect_to_accesskit(bounds));
        document.append(
            &mut builder,
            &mut vec![0],
            &mut field,
            &input,
            Some(&layout),
            None,
        );
        assert_eq!(field.text_align(), Some(TextAlign::Left));

        let cache = document.cache.borrow();
        let runs = &cache.as_ref().unwrap().runs;
        assert!(runs.iter().any(|run| run.line == 1));
        for run in runs {
            // The digits read left to right inside the right-aligned paragraph.
            let expected = if run.line == 0 {
                TextAlign::Left
            } else {
                TextAlign::Right
            };
            assert_eq!(run.node.text_align(), Some(expected));
        }
    }

    #[test]
    fn native_documents_choose_committed_or_marked_text_and_its_own_geometry() {
        let bounds = Rect::from_wh(320.0, 80.0);
        let document = &mut EditorDocument::default();
        let mut input = TextInput::new("AZ".into(), false);
        input.set_selection(2, 1);
        input.set_preedit("青🟢".into(), None);
        let publish = |document: &mut EditorDocument, input: &mut TextInput, marked_text| {
            let layout = test_layout(input);
            document.painted(&input.document_owner, input.revision());
            let mut builder = AccessibilityBuilder::with_document_options(
                "",
                bounds,
                DocumentOptions {
                    marked_text,
                    ..Default::default()
                },
            );
            let mut field = Node::new(Role::TextInput);
            field.set_bounds(rect_to_accesskit(bounds));
            let mut roots = Vec::new();
            let id = builder.push_text_input(
                &mut vec![0],
                field,
                EditableField {
                    input,
                    document,
                    layout: Some(&layout),
                    viewport: None,
                },
                None,
                &mut roots,
            );
            builder.set_focus(id);
            builder.finish(roots).into_physical_parts(1.0)
        };
        // One cached view exercised under both policies must never carry
        // provisional characters or their painted boxes into committed offsets.
        for marked_text in [true, false, true] {
            let (tree, _, mark) = publish(document, &mut input, marked_text);
            let runs: Vec<_> = tree
                .nodes
                .iter()
                .filter(|(_, n)| n.role() == Role::TextRun)
                .collect();
            let text: String = runs.iter().filter_map(|(_, n)| n.value()).collect();
            if marked_text {
                assert_eq!(text, "A青🟢");
                assert_eq!(mark.composition.unwrap().range, 1..4);
                assert!(
                    runs.iter()
                        .any(|(_, n)| n.bounds().is_some_and(|r| r.width() > 0.0))
                );
            } else {
                assert_eq!(text, "AZ");
                assert!(mark.composition.is_none());
                assert!(runs.iter().all(|(_, n)| {
                    n.character_widths()
                        .unwrap()
                        .iter()
                        .all(|&width| width == 0.0)
                }));
                let (_, field) = tree.nodes.iter().find(|(id, _)| *id == tree.focus).unwrap();
                let selection = field.text_selection().unwrap();
                assert_eq!(selection.anchor.character_index, 2);
                assert_eq!(selection.focus.character_index, 1);
            }
        }
        input.clear_preedit();
        let (tree, _, mark) = publish(document, &mut input, false);
        assert!(mark.composition.is_none());
        assert!(
            tree.nodes
                .iter()
                .any(|(_, n)| n.role() == Role::TextRun
                    && n.bounds().is_some_and(|r| r.width() > 0.0))
        );
    }

    #[test]
    fn soft_wrapped_graphemes_follow_the_painted_line_across_utf8_and_utf16() {
        let text = "🦀日本語 ".repeat(18);
        let mut input = TextInput::new(text.clone(), true);
        let layout = test_layout(&mut input);
        let (paragraph, _) = layout
            .document_paragraph(Rect::from_wh(320.0, 80.0))
            .unwrap();
        let glyphs = measure(&input, &text, None, Some(paragraph));
        assert!(
            glyphs.last().unwrap().line > 0,
            "the fixture must soft wrap"
        );
        // The layout's point lookup accepts UTF-8 bytes. The accessibility
        // pass walks line metrics in UTF-16, so these independent lookups must
        // agree even after a surrogate pair and multibyte Japanese characters.
        for glyph in glyphs {
            assert_eq!(
                Some(glyph.line),
                paragraph::line_at(paragraph, &text, CaretPosition::downstream(glyph.byte)),
                "byte {}",
                glyph.byte
            );
        }
    }
}
