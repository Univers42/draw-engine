//! Binding a text into a shape, giving a label back, and wrapping a text in a new shape:
//! the oracle's three bound-text actions (`packages/excalidraw/actions/actionBoundText.tsx@1118751f`).
//!
//! Each is one step of undo and changes only what a style may change
//! ([`DrawEngine::restylable`]): a loose locked element, or anything a peer holds, is
//! passed by. What each is offered for is read by the panel and the context menu from
//! [`DrawEngine::selection_style`], which asks the same questions as the actions below —
//! [`DrawEngine::bind_pair`], a label reached through [`DrawEngine::label_of`], a free text.

use std::cell::OnceCell;
use std::collections::HashSet;

use super::DrawEngine;
use crate::scene::{
    create_element, is_bindable_element, is_linear_element, resolved_line_height, source_text,
    DrawElement, DrawElementType, Geometry, TextAlign, VerticalAlign,
};
use crate::text::layout::{self, Laid};

/// `isTextBindableContainer` (`packages/element/src/typeChecks.ts@1118751f:240-253`): the
/// three shapes and the arrow — the oracle's sticky note is a kind this engine does not
/// have. Never a line.
pub(super) fn holds_text(element: &DrawElement) -> bool {
    is_bindable_element(element) || element.kind == DrawElementType::Arrow
}

/// A text on its own: `isTextElement && !isBoundToContainer`.
fn is_free_text(element: &DrawElement) -> bool {
    element.kind == DrawElementType::Text && element.container_id.is_none()
}

/// Makes `text` the label of `container_id`, centred in the middle and sizing itself —
/// what both binding actions write (`:178-183`, `:348-354`).
pub(super) fn as_label(mut text: DrawElement, container_id: &str) -> DrawElement {
    text.container_id = Some(container_id.to_owned());
    text.text_align = Some(TextAlign::Center);
    text.vertical_align = Some(VerticalAlign::Middle);
    // `autoResize: true`, which this engine writes as unset.
    text.auto_resize = None;
    text
}

impl DrawEngine {
    /// `actionBindText`'s predicate (`:128-154`): exactly two selected, a free text and a
    /// shape that can hold one and holds none, both ones a style may change. The text
    /// comes first.
    pub(super) fn bind_pair<'a>(
        &self,
        selected: &[&'a DrawElement],
        carried: &OnceCell<HashSet<String>>,
    ) -> Option<(&'a DrawElement, &'a DrawElement)> {
        let [a, b] = selected else {
            return None;
        };
        let (text, container) = if is_free_text(a) { (*a, *b) } else { (*b, *a) };
        (is_free_text(text)
            && holds_text(container)
            && self.live_label(container).is_none()
            && self.restylable(text, carried)
            && self.restylable(container, carried))
        .then_some((text, container))
    }

    /// "Bind text to the container" (`actionBindText.perform`, `:155-215`): the text
    /// becomes the shape's label, laid out in it — which grows a shape too small to hold
    /// it — directly above it in the stack, and the shape is what is left selected. The
    /// shape's height is remembered for [`Self::unbind_text`] to give back (`:204-208`).
    ///
    /// The text keeps its own groups, as the oracle's does; a label the engine makes by
    /// double click takes its shape's (`text.rs`).
    pub fn bind_text(&mut self) {
        let carried = OnceCell::new();
        let selected = self.panel_selection();
        let Some((text, container)) = self
            .bind_pair(&selected, &carried)
            .map(|(text, container)| (text.clone(), container.clone()))
        else {
            return;
        };
        let mut container = container;
        container.bound_text_id = Some(text.id.clone());
        let original_height = container.height.abs();
        let mut label = as_label(text, &container.id);
        if crate::scene::sticky::is_sticky_note(&container) {
            // A note and its label share one ink — the text's, unless it is transparent —
            // and the size the text had becomes the ceiling its fit shrinks below
            // (`actionBoundText.tsx@1118751f:171-202`).
            let ink = crate::scene::sticky::normalize_sticky_stroke(
                if crate::scene::is_transparent(&label.stroke_color) {
                    &container.stroke_color
                } else {
                    &label.stroke_color
                },
            );
            label.base_font_size = Some(crate::scene::sticky::normalize_sticky_font_size_at(
                label
                    .base_font_size
                    .unwrap_or_else(|| layout::font_size_of(&label)),
                layout::unit_of(&container),
            ));
            label.stroke_color.clone_from(&ink);
            container.stroke_color = ink;
        }
        let (label_id, container_id) = (label.id.clone(), container.id.clone());
        self.scene.put(container);
        let laid = self.laid_out(&label);
        self.put_laid(laid);
        // Over what growing it wrote: the height from before the bind (`:204-208`).
        self.original_container_heights
            .insert(container_id.clone(), original_height);
        // `pushTextAboveContainer` (`:218-236`).
        self.scene
            .place_above(std::slice::from_ref(&label_id), &container_id);
        self.apply_bindings();
        self.set_selection([container_id]);
        self.push_history();
        self.request_draw();
    }

    /// `text`, the label of `container`, as the free text it is once let go of: its typed
    /// lines, measured as they are, where it stood, in its container's frame. The half of
    /// "Unbind text" that is about the label; the container is the caller's to change.
    pub(crate) fn freed_label(
        &self,
        container: &DrawElement,
        mut text: DrawElement,
    ) -> DrawElement {
        // `computeBoundTextPosition` with the label as it is: where it is drawn.
        let at = layout::bound_text_position(container, &text);
        let source = source_text(&text).to_owned();
        let (width, height) = self.with_measure(|measure| {
            measure.size(
                &source,
                layout::setting_of(&text),
                resolved_line_height(&text),
            )
        });
        text.container_id = None;
        // Only a note's label has a ceiling (`:95`).
        text.base_font_size = None;
        text.frame_id.clone_from(&container.frame_id);
        // A label's own switch, which a free text says with `auto_resize`.
        text.wrap = None;
        text.text = Some(source);
        text.width = width;
        text.height = height;
        text.x = at.x;
        text.y = at.y;
        text
    }

    /// "Unbind text" (`actionUnbindText.perform`, `:69-121`): each selected shape's label
    /// is free text again — its typed lines, measured as they are, where it stood — and
    /// the shape takes back the height it remembers ([`Self::put_laid`],
    /// [`Self::forget_original_heights`]), or keeps the one it has.
    ///
    /// The text is in the shape's frame. The oracle's label carries its shape's `frameId`
    /// (`addElementsToFrame`, `packages/element/src/frame.ts@1118751f:538-632`), which the
    /// unbind leaves; here the shape carries membership for both (`scene/frame.rs`), so the
    /// text takes the shape's. Left out, it stayed behind when the frame moved.
    ///
    /// Divergence: an arrow keeps its geometry. The oracle writes the remembered height
    /// onto any container, and an arrow's extent is its points, which would contradict it.
    pub fn unbind_text(&mut self) {
        let carried = OnceCell::new();
        let pairs: Vec<(DrawElement, DrawElement)> = self
            .panel_selection()
            .into_iter()
            .filter(|element| {
                element.kind != DrawElementType::Text && self.restylable(element, &carried)
            })
            .filter_map(|element| {
                self.label_of(element, &carried)
                    .map(|label| (element.clone(), label.clone()))
            })
            .collect();
        if pairs.is_empty() {
            return;
        }
        for (mut container, text) in pairs {
            let text = self.freed_label(&container, text);
            container.bound_text_id = None;
            // `resetOriginalContainerCache` whatever the shape. The height is remembered
            // upright and given back with the sign the shape has now: one growth turned
            // upright stays on the edge it grew from. The oracle's shapes are never
            // mirrored, so it never meets the case.
            let height = self.original_container_heights.remove(&container.id);
            if crate::scene::sticky::is_sticky_note(&container) {
                // An empty note sits at its base height (`:103-107`).
                container = self
                    .with_measure(|measure| {
                        layout::sticky_layout(
                            &container,
                            None,
                            &crate::scene::sticky::StickyLayoutOpts::default(),
                            measure,
                        )
                    })
                    .container;
            } else if let Some(height) = height {
                if !is_linear_element(&container) {
                    container.height = height.copysign(container.height);
                }
            }
            self.scene.put(container);
            self.scene.put(text);
        }
        self.apply_bindings();
        self.push_history();
        self.request_draw();
    }

    /// "Wrap text in a container" (`actionWrapTextInContainer.perform`, `:269-376`): each
    /// selected free text gets a rectangle in the next element's style — fully opaque —
    /// a padding clear of it all round, in its groups and frame and at its angle,
    /// directly below it in the stack. The text is its label; the arrows bound to the
    /// text are bound to the rectangle instead. The rectangles are what is left selected.
    ///
    /// The frame is the text's even where the padding reaches past the frame's edge: the
    /// oracle sets it and judges nothing (`frameId: textElement.frameId`, `:313`), where a
    /// shape created here is otherwise judged where it lands. Judged, a text at a frame's
    /// edge lost its frame with the rectangle, and was left behind when the frame moved.
    pub fn wrap_text_in_container(&mut self) {
        let carried = OnceCell::new();
        let texts: Vec<DrawElement> = self
            .panel_selection()
            .into_iter()
            .filter(|element| is_free_text(element) && self.restylable(element, &carried))
            .cloned()
            .collect();
        if texts.is_empty() {
            return;
        }
        let mut containers = Vec::with_capacity(texts.len());
        for text in texts {
            // A text made at depth gets the box it would get at 100%, at its own scale.
            let scale = layout::unit_of(&text);
            let counted = self.counted(&text);
            let pad = layout::BOUND_TEXT_PADDING * scale;
            let mut container = create_element(
                DrawElementType::Rectangle,
                Geometry {
                    x: text.x - pad,
                    y: text.y - pad,
                    width: layout::container_dimension_at(
                        text.width,
                        DrawElementType::Rectangle,
                        None,
                        true,
                        scale,
                    ),
                    height: layout::container_dimension_at(
                        text.height,
                        DrawElementType::Rectangle,
                        None,
                        false,
                        scale,
                    ),
                },
                self.next_style_made(counted),
                self.now_ms,
            );
            container.opacity = 100.0;
            container.angle = text.angle;
            container.size_scale = text.size_scale;
            container.stroke_width *= counted.scale;
            container.group_ids.clone_from(&text.group_ids);
            container.frame_id.clone_from(&text.frame_id);
            container.bound_text_id = Some(text.id.clone());
            let container_id = container.id.clone();

            let bound: Vec<DrawElement> = self
                .scene
                .iter_ordered()
                .filter(|element| {
                    element.kind == DrawElementType::Arrow
                        && (element.start_binding.as_deref() == Some(text.id.as_str())
                            || element.end_binding.as_deref() == Some(text.id.as_str()))
                })
                .cloned()
                .collect();
            for mut arrow in bound {
                for end in [&mut arrow.start_binding, &mut arrow.end_binding] {
                    if end.as_deref() == Some(text.id.as_str()) {
                        *end = Some(container_id.clone());
                    }
                }
                self.scene.put(arrow);
            }

            let text_id = text.id.clone();
            self.scene.add(container);
            // `pushContainerBelowText` (`:238-256`): added on top, lifted to just above
            // the text, then the text lifted above it — the pair where the text was.
            self.scene
                .place_above(std::slice::from_ref(&container_id), &text_id);
            self.scene
                .place_above(std::slice::from_ref(&text_id), &container_id);
            let laid = self.laid_out(&as_label(text, &container_id));
            self.put_laid(laid);
            self.made_from(&container_id, super::pieces::MadeFrom::With(text_id));
            containers.push(container_id);
        }
        self.apply_bindings();
        self.set_selection(containers.clone());
        self.push_history_keeping_frames(&containers);
        self.request_draw();
    }

    /// Writes a text [`layout::layout_text`] laid out, and the shape it grew. A shape its
    /// label grew taller keeps that height when the label is let go: `redrawTextBoundingBox`
    /// remembers it (`packages/element/src/textElement.ts@1118751f:119-127`).
    ///
    /// Not the text editor's growth, which the oracle's editor leaves unremembered: it
    /// remembers the height the shape had when it opened (`wysiwyg/textWysiwyg.tsx@1118751f:
    /// 326-357`, [`super::TextEditSession::original_container_height`]).
    pub(super) fn put_laid(&mut self, laid: Laid) {
        if let Some(container) = laid.container {
            let taller = self
                .scene
                .get(&container.id)
                .is_some_and(|before| container.height > before.height.abs());
            if taller {
                self.original_container_heights
                    .insert(container.id.clone(), container.height);
            }
            self.scene.put(container);
        }
        self.scene.put(laid.text);
    }

    /// A shape resized — by a handle, with others, or flipped, which the oracle does by
    /// resizing — keeps its new height when its label is let go: `handleBindTextResize`
    /// forgets the remembered one (`packages/element/src/textElement.ts@1118751f:174`).
    pub(super) fn forget_original_heights<I>(&mut self, ids: I)
    where
        I: IntoIterator,
        I::Item: AsRef<str>,
    {
        for id in ids {
            self.original_container_heights.remove(id.as_ref());
        }
    }
}
