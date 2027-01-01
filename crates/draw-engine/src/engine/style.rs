use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};

use super::ArrowType;
use crate::camera::{Camera, WorldBounds};
use crate::engine::DrawEngine;
use crate::interaction::ease_out;
use crate::scene::{
    is_linear_element, Arrowhead, DrawElement, DrawElementStylePatch, DrawElementType,
};

/// The font sizes the contract stores (`fontSize`, `packages/contract/src/element.ts`).
/// The oracle has no ceiling; a size above this one would never save.
const FONT_SIZES: std::ops::RangeInclusive<f64> = 1.0..=1000.0;

/// `FONT_SIZE_RELATIVE_INCREASE_STEP` (`actions/actionProperties.tsx@1118751f:182`).
const FONT_SIZE_STEP: f64 = 0.1;

/// The oracle's hover preview skips a selection holding more texts, or more characters,
/// than this: every hover lays all of it out again (`actionProperties.tsx@1118751f:1203-1225`).
const PREVIEW_MAX_TEXTS: usize = 200;
const PREVIEW_MAX_CHARS: usize = 5000;

/// A size as the contract would store it, or `None` for one that is not a number.
pub(super) fn storable_font_size(size: f64) -> Option<f64> {
    size.is_finite()
        .then(|| size.clamp(*FONT_SIZES.start(), *FONT_SIZES.end()))
}

/// How long a reveal takes to ease in, matching the oracle's own
/// `animation: { duration: 300 }` (`App.tsx@1118751f`, `revealIfHidden`).
const CAMERA_REVEAL_MS: f64 = 300.0;

/// How long a discrete zoom/fit move (Shift+1/2/3, zoom in/out/reset, the zoom-bar
/// buttons) takes to ease — the oracle jumps for all of these (`actionCanvas.tsx@1118751f:
/// 378-407` computes `zoomToFitBounds` and applies it in the same tick, no `animation`), so
/// this is a deliberate divergence rather than a ported number; picked to read as brisk
/// rather than sluggish, the way `CAMERA_REVEAL_MS` already does for the flowchart reveal.
const CAMERA_ZOOM_MS: f64 = 250.0;

/// The margin Excalidraw keeps inside the UI it measures before revealing anything —
/// `getOffsets`' default `padding` (`components/App.viewport.ts@1118751f:586`).
const REVEAL_PADDING: f64 = 24.0;

/// An in-flight camera move, eased in time and interpolated as Excalidraw's
/// ([`crate::interpolate_camera`]). `DrawEngine::set_now` ticks it; a pan or zoom by the
/// person cancels it, as a gesture takes over from an animated `setViewport`
/// (`components/App.viewport.ts@1118751f:737-757`).
#[derive(Clone, Copy, Debug)]
pub(crate) struct CameraAnim {
    from: Camera,
    to: Camera,
    start_ms: f64,
    end_ms: f64,
}

impl DrawEngine {
    /// The live label of `container` that a style reaching the shape may change too
    /// ([`Self::restylable`]): not one a peer holds — typing into a label holds the label
    /// alone, and its shape stays selectable — nor a locked one the selection does not
    /// carry. Every write that reaches a label through its shape goes through here: the
    /// style panel's (`selection_style.rs`) and the text rows' below.
    pub(super) fn label_of(
        &self,
        container: &DrawElement,
        carried: &OnceCell<HashSet<String>>,
    ) -> Option<&DrawElement> {
        container
            .bound_text_id
            .as_deref()
            .and_then(|id| self.scene.get(id))
            .filter(|label| !label.is_deleted && self.restylable(label, carried))
    }

    /// Whether a style may change `element`, one of the selection or the label of one.
    /// `carried` is [`Self::carried_selection`], worked out the first time a locked
    /// element needs it — and so, with none selected, never: worked out for every read,
    /// it cost the panel's read of a whole selected board 80% more.
    ///
    /// Not a locked element the selection holds without carrying it — one a right-click
    /// selected so the menu can unlock it, or one a peer locked while it was held: a style
    /// chosen then passes it by. A locked member of a selected group is carried, and is
    /// restyled: the oracle selects every member of a clicked group with no lock filter
    /// (`selectGroupsForSelectedElements`, `packages/element/src/groups.ts@1118751f:66-140`)
    /// and restyles every selected element (`changeProperty`,
    /// `actions/actionProperties.tsx@1118751f:193-223`) — its lock filter,
    /// `shouldIgnoreElementFromSelection` (`packages/element/src/selection.ts@1118751f:33-34`),
    /// is the marquee's alone.
    ///
    /// Nor anything a peer holds, nor the label of a shape that is not ours to change —
    /// locked and not carried, or held by a peer: a label is laid out in its shape and
    /// grows it, so restyling the words restyles the shape.
    ///
    /// Nor a tracing picture in hand: its strength is its own (`underlay.rs`).
    pub(super) fn restylable(
        &self,
        element: &DrawElement,
        carried: &OnceCell<HashSet<String>>,
    ) -> bool {
        let ours = |el: &DrawElement| {
            !self.untouchable(el)
                || carried
                    .get_or_init(|| self.carried_selection())
                    .contains(&el.id)
        };
        !element.is_underlay() && ours(element) && self.container_of(element).is_none_or(ours)
    }

    /// The heads of the selected lines and arrows — `None` leaves that end as it is — and
    /// always of the next arrow drawn: `actionChangeArrowhead` sets
    /// `currentItemStartArrowhead` / `currentItemEndArrowhead` whatever is selected
    /// (`actions/actionProperties.tsx@1118751f:1944-1982`), and a new arrow is drawn with
    /// them (`components/App.tsx@1118751f:10251-10254`). What a style may not change is
    /// passed by ([`Self::restylable`]), and an end that already has the head is no edit.
    pub fn set_arrowheads(&mut self, start: Option<Arrowhead>, end: Option<Arrowhead>) {
        self.next_start_arrowhead = start.or(self.next_start_arrowhead);
        self.next_end_arrowhead = end.or(self.next_end_arrowhead);
        self.touch_style();
        let carried = OnceCell::new();
        let changed: Vec<DrawElement> = self
            .get_selected_elements()
            .into_iter()
            .filter(|element| is_linear_element(element) && self.restylable(element, &carried))
            .filter_map(|mut element| {
                let before = (element.start_arrowhead, element.end_arrowhead);
                element.start_arrowhead = start.or(element.start_arrowhead);
                element.end_arrowhead = end.or(element.end_arrowhead);
                (before != (element.start_arrowhead, element.end_arrowhead)).then_some(element)
            })
            .collect();
        if changed.is_empty() {
            return;
        }
        for element in changed {
            self.scene.put(element);
        }
        self.commit_style();
        self.request_draw();
    }

    /// The Arrow type row for the selected arrows, and always the next arrow's type, as
    /// `actionChangeArrowType` sets `currentItemArrowType` (`:2057-2242`, `:2229`). An
    /// arrow already of the type keeps the roundness — or the route — it has. One made
    /// elbow, or no longer elbow, is laid straight between its ends first
    /// ([`crate::scene::elbow::retype`]).
    pub fn set_arrow_type(&mut self, arrow_type: ArrowType) {
        self.next_arrow_type = arrow_type;
        self.touch_style();
        let carried = OnceCell::new();
        let changed: Vec<DrawElement> = self
            .get_selected_elements()
            .into_iter()
            .filter(|element| {
                element.kind == DrawElementType::Arrow
                    && ArrowType::of(element) != arrow_type
                    && self.restylable(element, &carried)
            })
            .collect();
        if changed.is_empty() {
            return;
        }
        let to_elbow = arrow_type == ArrowType::Elbow;
        let retyped: Vec<DrawElement> = {
            let board = crate::scene::elbow::Board::new(self.scene.iter_ordered());
            changed
                .into_iter()
                .map(|mut arrow| {
                    arrow.roundness = arrow_type.roundness();
                    if to_elbow || crate::scene::elbow::is_elbow(&arrow) {
                        let zoom = self.camera.scale;
                        crate::scene::elbow::retype(&mut arrow, to_elbow, &board, zoom);
                    }
                    arrow
                })
                .collect()
        };
        for arrow in retyped {
            self.scene.put(arrow);
        }
        self.apply_bindings();
        self.commit_style();
        self.request_draw();
    }

    /// What a new arrow takes from the panel rather than from the next style: its type
    /// (`currentItemArrowType`, where the Edges row's `currentItemRoundness` is only
    /// for lines and shapes) and the heads chosen, if any — `App.tsx@1118751f:10251-10276`.
    pub(super) fn style_new_arrow(&self, arrow: &mut DrawElement) {
        arrow.roundness = self.next_arrow_type.roundness();
        if self.next_arrow_type == ArrowType::Elbow {
            arrow.elbowed = Some(true);
            arrow.fixed_segments = Some(Vec::new());
        }
        arrow.start_arrowhead = self.next_start_arrowhead;
        arrow.end_arrowhead = self.next_end_arrowhead;
    }

    /// What the Shapes tool draws next: the toolbar's picker and the command palette's
    /// "Add <kind>" (`insertFigure`) queue a kind here before drawing or inserting, and
    /// this never touches whatever is selected — inserting a fresh shape must not restyle
    /// one already on the board.
    ///
    /// The inspector's own kind row picks a figure's *kind* the way
    /// [`Self::set_arrow_type`] picks an arrow's *type*: through the style patch instead
    /// (`apply_style`'s `figure_kind`, next to its `figure_sides` / `figure_ratio`), which
    /// restyles the selected figures **and** writes this same field, as one step of undo —
    /// so picking a kind with figures selected is visible, unlike calling this directly.
    pub fn set_next_figure(&mut self, figure: crate::scene::figure::FigureParams) {
        self.next_figure = figure;
        self.touch_style();
    }

    /// The figure the Shapes picker currently has queued, for the toolbar to show which
    /// one is pressed.
    pub fn next_figure(&self) -> crate::scene::figure::FigureParams {
        self.next_figure.clone()
    }

    /// A size for the selected texts and the labels their shapes carry, or for the next
    /// text when nothing is selected — within what the contract stores; a size that is
    /// not a number is ignored.
    pub fn set_font_size(&mut self, size: f64) {
        self.write_font_size(&DrawElementStylePatch {
            font_size: Some(size),
            ..Default::default()
        });
    }

    /// [`Self::set_font_size`] for a size picked by name, S to XL: `key` is what the name is
    /// on the board, and in a scene it stands for [`crate::scene::SCENE_KEY`] times that.
    pub fn set_font_size_key(&mut self, key: f64) {
        self.write_font_size(&DrawElementStylePatch {
            font_size_key: Some(key),
            ..Default::default()
        });
    }

    fn write_font_size(&mut self, patch: &DrawElementStylePatch) {
        self.take_next_font_size(patch);
        self.touch_style();
        // Through `selected_texts` rather than the raw selection, so resizing works with
        // a labelled shape selected — which is the only thing you *can* select once a
        // shape has a label.
        let sticky = self.sticky_labels();
        // Each text's own: 20 is "medium", and for a text that is not at 100% medium is
        // twenty of its own units ([`Self::counted`]). Written as the world's, a text made
        // at 100,000% and given "large" became a text a hundred thousand times its
        // neighbours' size.
        let sizes = self.stored_font_sizes(patch);
        if sizes.is_empty() {
            return;
        }
        self.relayout_selected_texts(
            |text| {
                if let Some(&size) = sizes.get(&text.id) {
                    set_user_font_size(text, size, sticky.contains(&text.id));
                }
            },
            true,
        );
        self.refloor_text_session();
    }

    /// Ctrl/Cmd+Shift+> and <: `actionIncreaseFontSize` / `actionDecreaseFontSize`
    /// (`actionProperties.tsx@1118751f:1095-1141`). Each selected text, and each label a
    /// selected shape carries, a tenth bigger — or back by the same factor — from its own
    /// size, rounded as `Math.round` rounds, and laid out again as a picked size is. The
    /// next text's size follows only when they all end at the same one, and with nothing
    /// selected nothing changes (`changeFontSize`, `:294-354`). Within what the contract
    /// stores, where the oracle has no ceiling.
    pub fn step_font_size(&mut self, increase: bool) {
        let step = |size: f64| {
            let next = if increase {
                size * (1.0 + FONT_SIZE_STEP)
            } else {
                (1.0 / (1.0 + FONT_SIZE_STEP)) * size
            };
            storable_font_size(crate::text::layout::js_round(next)).unwrap_or(size)
        };
        // Stepped as the number each text's size is ([`Self::counted`]): the rounding is to
        // a whole point of the text's own, or of its scene's, and so are the limits. A text made at
        // 100,000% is a five-thousandth of a point of the world's.
        let sizes: Vec<f64> = self
            .selected_texts()
            .iter()
            .map(|text| step(self.user_font_size(text) / self.counted(text).scale))
            .collect();
        let Some(&first) = sizes.first() else {
            return;
        };
        if sizes.iter().all(|&size| size == first) {
            self.next_font_size = first;
            self.next_font_is_key = false;
        }
        self.touch_style();
        // Read before the loop writes: a note's label steps from its ceiling
        // (`getBaseFontSize`, `actionProperties.tsx@1118751f:1105`, `:1128`).
        let sticky = self.sticky_labels();
        let units: HashMap<String, f64> = self
            .selected_texts()
            .into_iter()
            .map(|text| {
                let scale = self.counted(&text).scale;
                (text.id, scale)
            })
            .collect();
        self.relayout_selected_texts(
            |text| {
                let sticky = sticky.contains(&text.id);
                let from = if sticky {
                    text.base_font_size
                        .unwrap_or(crate::text::layout::font_size_of(text))
                } else {
                    crate::text::layout::font_size_of(text)
                };
                let unit = units.get(&text.id).copied().unwrap_or(1.0);
                set_user_font_size(text, step(from / unit) * unit, sticky);
            },
            true,
        );
        self.refloor_text_session();
    }

    /// Writes `change` into every selected text, lays each out again from its source
    /// (`redrawTextBoundingBox`), grows the shapes that no longer hold their labels, and
    /// commits — which stamps only what changed. With `anchor_font_resize`, a free
    /// auto-sizing text keeps its aligned edge and its vertical middle
    /// (`offsetElementAfterFontResize`); otherwise a free text stays where it is, as the
    /// oracle's family and alignment changes leave it.
    ///
    /// A text being typed is written here too, and its editor closing commits it
    /// ([`Self::commit_style`]): committed now, a new one would leave an empty text for
    /// undo to bring back.
    fn relayout_selected_texts(
        &mut self,
        change: impl Fn(&mut DrawElement),
        anchor_font_resize: bool,
    ) {
        if !self.write_relayout_selected_texts(change, anchor_font_resize) {
            return;
        }
        self.apply_bindings();
        self.commit_style();
        self.request_draw();
    }

    /// [`Self::relayout_selected_texts`]'s write, without the bindings pass or the
    /// commit — shared with [`Self::set_text_wrap`], which writes this and
    /// [`Self::write_text_auto_resize`] as one step, and with `apply_style`
    /// (`selection_style.rs`) for a preset's font. Says whether there was a selected text
    /// to lay out.
    pub(super) fn write_relayout_selected_texts(
        &mut self,
        change: impl Fn(&mut DrawElement),
        anchor_font_resize: bool,
    ) -> bool {
        let texts = self.selected_texts();
        if texts.is_empty() {
            return false;
        }
        for prev in texts {
            let mut next = prev.clone();
            change(&mut next);
            let mut laid = self.laid_out(&next);
            if anchor_font_resize {
                if let Some(at) = crate::text::layout::font_resize_anchor(&prev, &laid.text) {
                    laid.text.x = at.x;
                    laid.text.y = at.y;
                }
            }
            self.put_laid(laid);
        }
        true
    }

    /// The family for the selected text, or for the next text written when nothing is
    /// selected. The family's own line height comes with it (`changeFontFamily`,
    /// `actionProperties.tsx@1118751f:1285-1290`), and the text is laid out again where
    /// it stands. An id the engine does not draw with is ignored.
    pub fn set_font_family(&mut self, family: u8) {
        let Some(line_height) = crate::text::font::family(family).map(|f| f.line_height) else {
            return;
        };
        self.next_font_family = family;
        self.touch_style();
        self.relayout_selected_texts(
            |text| {
                text.font_family = Some(family);
                text.line_height = Some(line_height);
            },
            false,
        );
        self.refloor_text_session();
    }

    /// Shows `family` on the selected texts without committing it — the font picker's
    /// hover (`onHover`, `actionProperties.tsx@1118751f:1465-1471`) — and `None` gives
    /// back what the last one changed (`onLeave`, `resetAll`, `:1472-1478`). Each hover
    /// gives the last one back first, so none is laid out from another. Picking commits
    /// with [`Self::set_font_family`], against what was there before the first hover: one
    /// step of undo. As the oracle's, a selection of more than 200 texts or 5000
    /// characters is not previewed. What a peer takes meanwhile is given back to them
    /// (`peers.rs`), as for [`Self::preview_style`].
    ///
    /// A text being typed, and its shape, are given back as the first hover found them —
    /// what was typed, and a size stepped meanwhile — as the oracle's picker caches the
    /// editing text when it opens (`actionProperties.tsx@1118751f:1484-1499`), rather than
    /// as they were committed.
    ///
    /// The host loads the face first, as for [`Self::set_font_family`].
    pub fn preview_font_family(&mut self, family: Option<u8>) {
        let gave_back = self.give_back_style_preview();
        let line_height = family
            .and_then(crate::text::font::family)
            .map(|font| font.line_height);
        if let (Some(family), Some(line_height)) = (family, line_height) {
            let texts = self.selected_texts();
            let chars: usize = texts
                .iter()
                .map(|text| crate::scene::source_text(text).chars().count())
                .sum();
            if texts.len() <= PREVIEW_MAX_TEXTS && chars <= PREVIEW_MAX_CHARS {
                for prev in texts {
                    let mut next = prev.clone();
                    next.font_family = Some(family);
                    next.line_height = Some(line_height);
                    let laid = self.laid_out(&next);
                    if let Some(container) = laid.container {
                        self.put_previewed(container);
                    }
                    if laid.text != prev {
                        self.put_previewed(laid.text);
                    }
                }
            }
        }
        if gave_back || !self.style_preview.is_empty() {
            self.touch_style();
            self.request_draw();
        }
    }

    /// Gives back what the style preview in progress changed — a font hovered, the opacity
    /// slider mid-drag — as it was before it: a copy a font preview found as a change of
    /// ours is put back, anything else is no longer changed. Says whether there was any.
    pub(super) fn give_back_style_preview(&mut self) -> bool {
        let previewed: Vec<(String, Option<DrawElement>)> = self.style_preview.drain().collect();
        let gave_back = !previewed.is_empty();
        for (id, found) in previewed {
            match found {
                Some(found) => self.scene.put(found),
                None => self.drop_local_change(&id),
            }
        }
        gave_back
    }

    /// Shows how the selected texts' letters would be drawn, uncommitted — a slider of the
    /// weight, spacing and width rows in motion. As [`Self::preview_font_family`]: each
    /// value gives the last one back first, so none is laid out from another, and too many
    /// texts are not previewed. Says whether anything changed on the board.
    pub(super) fn preview_lettering(&mut self, lettering: crate::scene::Lettering) -> bool {
        let gave_back = self.give_back_style_preview();
        let texts = self.selected_texts();
        let chars: usize = texts
            .iter()
            .map(|text| crate::scene::source_text(text).chars().count())
            .sum();
        if texts.len() > PREVIEW_MAX_TEXTS || chars > PREVIEW_MAX_CHARS {
            return gave_back;
        }
        for prev in texts {
            let mut next = prev.clone();
            lettering.write(&mut next);
            let mut laid = self.laid_out(&next);
            if let Some(at) = crate::text::layout::font_resize_anchor(&prev, &laid.text) {
                laid.text.x = at.x;
                laid.text.y = at.y;
            }
            if let Some(container) = laid.container {
                self.put_previewed(container);
            }
            if laid.text != prev {
                self.put_previewed(laid.text);
            }
        }
        gave_back || !self.style_preview.is_empty()
    }

    /// The one element selected, when it is one that turns: not a frame, which the oracle
    /// never turns (`transformHandles.ts@1118751f:306-311`), not an elbow arrow, which is
    /// routed (`:282-288`), not a label, which is as its shape is, and nothing a style may
    /// not change ([`Self::restylable`]).
    pub(super) fn turnable(&self) -> Option<&DrawElement> {
        let selection = self.panel_selection();
        let [element] = selection.as_slice() else {
            return None;
        };
        let turns = element.kind != DrawElementType::Frame
            && !crate::scene::elbow::is_elbow(element)
            && element.container_id.is_none()
            && self.restylable(element, &OnceCell::new());
        turns.then_some(*element)
    }

    /// Turns the one element selected to `degrees`, clockwise from upright, about its
    /// middle: the handle above its box, by number ([`Self::turn_to`]). Its label turns
    /// with it, the arrows bound to it follow, and it is one step — the oracle's typed
    /// angle (`handleDegreeChange`, `Stats/Angle.tsx@1118751f:31-57`). An angle that is not
    /// a number, or the one it has, changes nothing.
    pub fn set_selection_angle(&mut self, degrees: f64) {
        if !degrees.is_finite() {
            return;
        }
        let angle = (degrees % 360.0).to_radians();
        let Some(id) = self
            .turnable()
            .filter(|element| element.angle != angle)
            .map(|element| element.id.clone())
        else {
            return;
        };
        self.turn_to(&id, angle);
        self.commit_style();
        self.touch_style();
    }

    /// Puts what a font preview changed, remembering what it found when that was already
    /// a change of ours — the text being typed and its shape — to give it back as found.
    fn put_previewed(&mut self, element: DrawElement) {
        let found = self
            .scene
            .committed(&element.id)
            .and_then(|_| self.scene.get(&element.id).cloned());
        self.style_preview.insert(element.id.clone(), found);
        self.scene.put(element);
    }

    /// The families the board's texts are drawn in, each once — the font picker's "In
    /// this scene" (`Fonts.getSceneFamilies`, `fonts/Fonts.ts@1118751f:94-96`). The system
    /// stack a text with no family is drawn in is not one the picker offers.
    pub fn scene_font_families(&self) -> Vec<u8> {
        let mut families = Vec::new();
        for element in self.scene.iter_ordered() {
            if element.kind != DrawElementType::Text {
                continue;
            }
            if let Some(family) = crate::scene::resolved_font_family(element) {
                if !families.contains(&family) {
                    families.push(family);
                }
            }
        }
        families
    }

    /// The family of the first selected text — `0` for the system stack a text with none
    /// is drawn in — or the next text's when nothing is selected.
    pub fn get_font_family(&self) -> u8 {
        self.selected_texts()
            .first()
            .map_or(self.next_font_family, |text| {
                crate::scene::resolved_font_family(text).unwrap_or(crate::text::FontKey::LEGACY)
            })
    }

    /// Whether the selected free texts size to their text (`true`) or keep a fixed width
    /// their lines wrap in (`false`). Back to auto-sizing, a text takes its typed lines
    /// and its measured size, and the point its alignment pins stays put
    /// (`actionTextAutoResize`, `actions/actionTextAutoResize.ts@1118751f`), and the
    /// arrows bound to it are re-routed to its new box (`updateBoundElements` there). To
    /// fixed, it keeps the width it has. Labels are left alone: their shape decides.
    pub fn set_text_auto_resize(&mut self, auto_resize: bool) {
        if !self.write_text_auto_resize(auto_resize) {
            return;
        }
        self.apply_bindings();
        self.commit_style();
        self.request_draw();
    }

    /// [`Self::set_text_auto_resize`]'s write, without the bindings pass or the commit —
    /// shared with [`Self::set_text_wrap`]. Says whether there was a selected free text
    /// to write.
    fn write_text_auto_resize(&mut self, auto_resize: bool) -> bool {
        let texts: Vec<DrawElement> = self
            .selected_texts()
            .into_iter()
            .filter(|text| text.container_id.is_none())
            .filter(|text| crate::scene::is_auto_resize(text) != auto_resize)
            .collect();
        if texts.is_empty() {
            return false;
        }
        for prev in texts {
            let mut next = prev.clone();
            next.auto_resize = Some(auto_resize);
            let mut laid = self.laid_out(&next);
            if auto_resize {
                let at = crate::text::layout::auto_resize_anchor(
                    &prev,
                    laid.text.width,
                    laid.text.height,
                );
                laid.text.x = at.x;
                laid.text.y = at.y;
            }
            self.scene.put(laid.text);
        }
        true
    }

    /// Whether the selected labels wrap inside their shapes (`true`, the oracle's only
    /// way) or keep their typed lines and widen the shape to hold them (`false`).
    pub fn set_label_wrap(&mut self, wrap: bool) {
        let any_label = self
            .selected_texts()
            .iter()
            .any(|text| text.container_id.is_some());
        if !any_label {
            return;
        }
        self.relayout_selected_texts(
            |text| {
                if text.container_id.is_some() {
                    text.wrap = Some(wrap);
                }
            },
            false,
        );
    }

    /// [`Self::set_text_auto_resize`] and [`Self::set_label_wrap`] together, as one step
    /// of undo: the wrap row's own sense — `true` keeps a free text at its width and
    /// wraps a label in its shape ("Wrap"), `false` sizes a free text to its glyphs and
    /// widens a label's shape to hold its lines ("Grow", `TEXT_WRAPS`, `inspector.ts`).
    /// Before this, a selection holding both a free text and a label took two separate
    /// engine calls from the row's picker, and so two steps.
    pub fn set_text_wrap(&mut self, wrap: bool) {
        let wrote_text = self.write_text_auto_resize(!wrap);
        let any_label = self
            .selected_texts()
            .iter()
            .any(|text| text.container_id.is_some());
        let wrote_label = any_label
            && self.write_relayout_selected_texts(
                |text| {
                    if text.container_id.is_some() {
                        text.wrap = Some(wrap);
                    }
                },
                false,
            );
        if !wrote_text && !wrote_label {
            return;
        }
        self.apply_bindings();
        self.commit_style();
        self.request_draw();
    }

    /// The size the panel shows: the first selected text's, as the number it was given
    /// ([`Self::counted`]), or the next text's with none selected.
    pub fn get_font_size(&self) -> f64 {
        self.selected_texts()
            .first()
            .filter(|el| el.font_size.is_some())
            .map_or_else(
                || self.next_font_size_in(self.next_unit()),
                |el| self.user_font_size(el) / self.counted(el).scale,
            )
    }

    /// The size a text was given: a note's label's ceiling, which its fit shrinks below
    /// and the panel shows, or any other text's own size (`getBaseFontSize`,
    /// `packages/element/src/stickyNote.ts@1118751f:405-413`).
    pub(super) fn user_font_size(&self, text: &DrawElement) -> f64 {
        crate::scene::sticky::label_ceiling(text, self.container_of(text))
    }

    /// The selected texts that are notes' labels, whose picked size is their ceiling.
    pub(super) fn sticky_labels(&self) -> HashSet<String> {
        self.selected_texts()
            .into_iter()
            .filter(|text| {
                self.container_of(text)
                    .is_some_and(crate::scene::sticky::is_sticky_note)
            })
            .map(|text| text.id)
            .collect()
    }

    /// Every text the alignment controls should act on, for the current selection.
    ///
    /// A bound label is not separately selectable — clicking a shape with a label in it
    /// selects the shape — so following `bound_text_id` is not a convenience here, it is
    /// the difference between the control working on labels and being dead for all of
    /// them. A label a peer holds is not followed ([`Self::label_of`]), and nothing a
    /// style may not change is taken ([`Self::restylable`]). Deduplicated by id, because
    /// selecting a shape *and* a loose text must not visit anything twice.
    pub(super) fn selected_texts(&self) -> Vec<crate::scene::DrawElement> {
        let carried = OnceCell::new();
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for element in self.get_selected_elements() {
            if !self.restylable(&element, &carried) {
                continue;
            }
            let candidate = if element.kind == crate::scene::DrawElementType::Text {
                Some(element)
            } else {
                self.label_of(&element, &carried).cloned()
            };
            if let Some(text) = candidate {
                if seen.insert(text.id.clone()) {
                    out.push(text);
                }
            }
        }
        out
    }

    /// Horizontal alignment for the selected text, or for the next text drawn when
    /// nothing is selected — the same way the stroke colour behaves. Without the second
    /// half, choosing an alignment before typing would do nothing and read as a dead
    /// button.
    pub fn set_text_align(&mut self, align: crate::scene::TextAlign) {
        self.next_text_align = Some(align);
        self.touch_style();
        let texts = self.selected_texts();
        if texts.is_empty() {
            return;
        }
        self.relayout_selected_texts(|text| text.text_align = Some(align), false);
    }

    pub fn get_text_align(&self) -> crate::scene::TextAlign {
        self.selected_texts()
            .first()
            .map(crate::scene::resolved_text_align)
            .or(self.next_text_align)
            .unwrap_or(crate::scene::TextAlign::Left)
    }

    /// Vertical alignment. Unlike the horizontal one this is a *position*: the label is a
    /// real element with its own `y`, so the value has to be followed by a relayout or
    /// the label stays where it was until something unrelated moves it.
    pub fn set_vertical_align(&mut self, align: crate::scene::VerticalAlign) {
        self.next_vertical_align = Some(align);
        self.touch_style();
        let texts = self.selected_texts();
        if texts.is_empty() {
            return;
        }
        self.relayout_selected_texts(|text| text.vertical_align = Some(align), false);
    }

    pub fn get_vertical_align(&self) -> crate::scene::VerticalAlign {
        self.selected_texts()
            .first()
            .map(crate::scene::resolved_vertical_align)
            .or(self.next_vertical_align)
            .unwrap_or(crate::scene::VerticalAlign::Top)
    }

    pub fn zoom_at(&mut self, sx: f64, sy: f64, factor: f64) {
        self.camera_anim = None;
        self.set_camera(crate::zoom_at(self.camera, sx, sy, factor));
        self.bump_motion();
    }

    /// One wheel event, anchored at the cursor.
    ///
    /// The host passes the raw `deltaY` and nothing else: how far a wheel event is worth
    /// is arithmetic, it differs per browser and per device, and every platform this
    /// engine is embedded in would otherwise have to get it right independently.
    ///
    /// Returns early when the step changes nothing, which is the common case at either
    /// zoom limit — a trackpad goes on sending ticks for as long as the fingers move, and
    /// publishing a camera event for each would repaint the whole scene to produce the
    /// identical picture.
    pub fn wheel_zoom(&mut self, sx: f64, sy: f64, delta_y: f64) {
        let next = crate::camera::wheel_zoom_scale(self.camera.scale, delta_y);
        if next == self.camera.scale {
            return;
        }
        // Nor when the step asked for more and got nothing: far from the origin the zoom
        // stops short of the limit (`camera::precise_zoom`), and every tick past that asks.
        // The wheel has the camera now either way: a zoom that was on its way stops.
        let camera = crate::zoom_to(self.camera, sx, sy, next);
        self.camera_anim = None;
        if camera == self.camera {
            return;
        }
        self.set_camera(camera);
        self.bump_motion();
    }

    pub fn set_camera(&mut self, camera: crate::camera::Camera) {
        self.camera = camera;
        self.events.camera = Some(camera);
        self.request_draw();
    }

    pub fn pan_by(&mut self, dx_screen: f64, dy_screen: f64) {
        self.camera_anim = None;
        self.set_camera(crate::pan_by(self.camera, dx_screen, dy_screen));
        self.bump_motion();
    }

    pub fn fit(&mut self, padding: f64) {
        if let Some(bounds) = self.scene.bounds() {
            let target = crate::fit_bounds(bounds, self.width, self.height, padding);
            self.animate_camera_to(target, CAMERA_ZOOM_MS);
        }
    }

    /// Frame what is selected, rather than the whole board.
    ///
    /// The command `fit` cannot stand in for: a fit has to hold everything, so the thing
    /// you are working on ends up as small as the furthest stray shape allows. Does
    /// nothing when the selection is empty — framing "nothing" has no meaning, and
    /// jumping somewhere arbitrary is the worst of the available answers.
    pub fn zoom_to_selection(&mut self, padding: f64) {
        let selected = self.get_selected_elements();
        if selected.is_empty() {
            return;
        }
        let Some(bounds) = crate::scene_bounds(selected.iter()) else {
            return;
        };
        let target = crate::fit_bounds(bounds, self.width, self.height, padding);
        self.animate_camera_to(target, CAMERA_ZOOM_MS);
    }

    /// Move by a screenful, in units of pages.
    ///
    /// `PAGE_OVERLAP` is the point: moving exactly one screen leaves nothing in common
    /// between the two views, so you lose your place at every press. Keeping a strip of
    /// the old view is what makes paging better than dragging.
    ///
    /// Screen pixels, not world units, so a page is a screenful at every zoom level.
    /// Scaling it by the zoom would make paging useless exactly when it is most needed.
    pub fn page_by(&mut self, pages_x: f64, pages_y: f64) {
        /// How much of the outgoing view is still visible after a page.
        const PAGE_OVERLAP: f64 = 0.15;
        let step_x = self.width * (1.0 - PAGE_OVERLAP);
        let step_y = self.height * (1.0 - PAGE_OVERLAP);
        self.pan_by(-pages_x * step_x, -pages_y * step_y);
    }

    /// Where the camera is headed: the in-flight animation's own end, or `self.camera`
    /// when nothing is animating. A relative move (zoom in/out/reset) computed from
    /// `self.camera` mid-flight would compound onto wherever the ease had *visually*
    /// reached rather than onto the move already queued — a key held for repeat, or a
    /// fast double-click on the zoom-bar button, would spend a step doing nothing.
    pub fn camera_target(&self) -> Camera {
        self.camera_anim.map(|anim| anim.to).unwrap_or(self.camera)
    }

    /// Eased, unlike [`Self::zoom_at`] itself: that one also anchors a pinch or a wheel
    /// notch, which must land the instant the finger or the wheel does. `crate::zoom_at` —
    /// the pure function `zoom_at` calls internally — computes the target from
    /// [`Self::camera_target`] without touching `self.camera`, so the ease starts from
    /// exactly where the jump would have.
    pub fn zoom_in(&mut self) {
        let target = crate::zoom_at(
            self.camera_target(),
            self.width / 2.0,
            self.height / 2.0,
            1.2,
        );
        self.animate_camera_to(target, CAMERA_ZOOM_MS);
    }

    pub fn zoom_out(&mut self) {
        let target = crate::zoom_at(
            self.camera_target(),
            self.width / 2.0,
            self.height / 2.0,
            1.0 / 1.2,
        );
        self.animate_camera_to(target, CAMERA_ZOOM_MS);
    }

    pub fn zoom_reset(&mut self) {
        let base = self.camera_target();
        let target = crate::zoom_at(base, self.width / 2.0, self.height / 2.0, 1.0 / base.scale);
        self.animate_camera_to(target, CAMERA_ZOOM_MS);
    }

    /// The host's UI over each side of the canvas, in CSS pixels, measured the way
    /// Excalidraw measures its `[data-viewport-ui]` panels (`App.viewport.ts@1118751f:
    /// 502-566`) — `apps/web`'s `viewportOffsets.ts`. What [`Self::reveal_if_hidden`]
    /// keeps clear of.
    pub fn set_viewport_offsets(&mut self, offsets: crate::Offsets) {
        self.viewport_offsets = offsets;
    }

    /// Brings `bounds` into view unless it is already wholly there, clear of the host's UI
    /// and a margin: the camera eases over [`CAMERA_REVEAL_MS`] to centre it, zoomed out to
    /// hold it or in, up to 100%, on something small. Excalidraw's `revealIfHidden`
    /// (`components/App.tsx@1118751f:5197-5222`) — `isElementCompletelyInViewport`, then
    /// `setViewport({ fit: "scale-down", animation: { duration: 300 }, offsets: { ui:
    /// true } })` — which the flowchart runs on every press and at its commit and every
    /// Alt+Arrow step (`engine/flowchart.rs`).
    pub(crate) fn reveal_if_hidden(&mut self, bounds: WorldBounds, natural: f64) {
        let offsets = self.room_offsets();
        let top_left = crate::screen_to_world(self.camera, offsets.left, offsets.top);
        let bottom_right = crate::screen_to_world(
            self.camera,
            self.width - offsets.right,
            self.height - offsets.bottom,
        );
        if bounds.min_x >= top_left.x
            && bounds.min_y >= top_left.y
            && bounds.max_x <= bottom_right.x
            && bounds.max_y <= bottom_right.y
        {
            return;
        }
        let target = crate::zoom_to_fit_bounds_at(
            bounds,
            self.width,
            self.height,
            offsets,
            crate::ViewportFit::ScaleDown,
            natural,
        );
        self.animate_camera_to(target, CAMERA_REVEAL_MS);
    }

    /// Moves the view just far enough that what is selected is not under `covered`, a part
    /// of the canvas the host has just put rows over, in canvas pixels: she is about to
    /// change it there, and has to see it change. Nothing when it is not under it.
    ///
    /// To whichever side of `covered` it fits in with the shortest move; where it fits in
    /// none, to the side with the most room, its near edge in it. The zoom stays. Ours,
    /// 2026-12-30: the oracle leaves a selection under its phone sheet.
    pub fn show_selection_beside(&mut self, covered: WorldBounds) {
        let selected = self.get_selected_elements();
        let Some(bounds) = crate::scene::scene_outline_bounds(selected.iter()) else {
            return;
        };
        let from = crate::world_to_screen(self.camera, bounds.min_x, bounds.min_y);
        let to = crate::world_to_screen(self.camera, bounds.max_x, bounds.max_y);
        if from.x >= covered.max_x
            || to.x <= covered.min_x
            || from.y >= covered.max_y
            || to.y <= covered.min_y
        {
            return;
        }
        let ui = self.viewport_offsets;
        // Each side: how much room it has, how long the selection is that way, and the move
        // that puts it against `covered` — or, too long for the room, at its far end.
        let beside = |room: f64, long: f64, against: f64, far: f64| {
            let fits = long + 2.0 * REVEAL_PADDING <= room;
            (fits, room, if fits { against } else { far })
        };
        let (long, tall) = (to.x - from.x, to.y - from.y);
        let pad = REVEAL_PADDING;
        let sides = [
            (
                beside(
                    covered.min_y - ui.top,
                    tall,
                    covered.min_y - pad - to.y,
                    ui.top + pad - from.y,
                ),
                [0.0, 1.0],
            ),
            (
                beside(
                    self.width - ui.right - covered.max_x,
                    long,
                    covered.max_x + pad - from.x,
                    covered.max_x + pad - from.x,
                ),
                [1.0, 0.0],
            ),
            (
                beside(
                    covered.min_x - ui.left,
                    long,
                    covered.min_x - pad - to.x,
                    ui.left + pad - from.x,
                ),
                [1.0, 0.0],
            ),
        ];
        let best = sides.iter().min_by(|(a, _), (b, _)| {
            b.0.cmp(&a.0).then(if a.0 {
                a.2.abs().total_cmp(&b.2.abs())
            } else {
                b.1.total_cmp(&a.1)
            })
        });
        let Some(((_, _, by), [across, down])) = best else {
            return;
        };
        let base = self.camera;
        self.animate_camera_to(
            Camera {
                x: base.x + by * across,
                y: base.y + by * down,
                ..base
            },
            CAMERA_REVEAL_MS,
        );
    }

    /// What a fit keeps clear of: the host's chrome ([`Self::set_viewport_offsets`]) and
    /// a margin on every side — the oracle's `getOffsets()` (`App.viewport.ts@1118751f:
    /// 586-606`).
    fn room_offsets(&self) -> crate::Offsets {
        let ui = self.viewport_offsets;
        crate::Offsets {
            top: ui.top + REVEAL_PADDING,
            right: ui.right + REVEAL_PADDING,
            bottom: ui.bottom + REVEAL_PADDING,
            left: ui.left + REVEAL_PADDING,
        }
    }

    /// Shift+1: everything on the board, zoomed out to hold it or in, up to 100% —
    /// `actionZoomToFit` (`actions/actionCanvas.tsx@1118751f:378-410`).
    pub fn zoom_to_fit(&mut self) {
        self.fit_to_view(false, crate::ViewportFit::ScaleDown);
    }

    /// Shift+2: the selection, or everything when nothing is selected, no closer than
    /// 100% — `actionZoomToFitSelectionInViewport` (`actionCanvas.tsx@1118751f:290-334`).
    pub fn zoom_to_fit_selection_in_viewport(&mut self) {
        self.fit_to_view(true, crate::ViewportFit::ScaleDown);
    }

    /// Shift+3: the selection, or everything, at whatever zoom fills the room —
    /// `actionZoomToFitSelection` (`actionCanvas.tsx@1118751f:336-376`).
    ///
    /// Divergence, 2026-12-30: on an empty board it does nothing. The oracle fits the
    /// origin, which has no size, and lands at its zoom limit, 3000%; on a French keyboard
    /// Shift+3 is how a "3" is typed, so a person met that by reaching for a tool.
    pub fn zoom_to_fit_selection(&mut self) {
        self.fit_to_view(true, crate::ViewportFit::Contain);
    }

    /// The scene `frame`, whole and clear of the host's chrome, no closer than 100%: where a
    /// picture to trace over has just been laid. Whether there is such a scene. Ours; the
    /// selection is left alone, so this is not [`Self::zoom_to_fit_selection_in_viewport`].
    pub fn zoom_to_fit_scene(&mut self, frame: &str) -> bool {
        let Some(frame) = self.live_frame(frame) else {
            return false;
        };
        let target = crate::zoom_to_fit_bounds_at(
            crate::scene::element_bounds(frame),
            self.width,
            self.height,
            self.room_offsets(),
            crate::ViewportFit::ScaleDown,
            frame.unit().recip(),
        );
        self.animate_camera_to(target, CAMERA_ZOOM_MS);
        true
    }

    /// The scene `frame`, near enough to be written on: as [`Self::zoom_to_fit_scene`] has it,
    /// and closer when it would be less than `width` by `height` pixels there — or than the
    /// room, where that is smaller. A scene longer one way than the room then goes past it,
    /// and its words are in the part that is seen ([`super::SceneBox::sheet`]).
    ///
    /// Asked again on the way there it goes on, and does not begin again: a host asks at each
    /// letter. Ours, 2027-01-01.
    pub fn zoom_to_write_on(&mut self, frame: &str, width: f64, height: f64) -> bool {
        let Some(frame) = self.live_frame(frame) else {
            return false;
        };
        let bounds = crate::scene::element_bounds(frame);
        let offsets = self.room_offsets();
        let fit = crate::zoom_to_fit_bounds_at(
            bounds,
            self.width,
            self.height,
            offsets,
            crate::ViewportFit::ScaleDown,
            frame.unit().recip(),
        );
        let least = |wanted: f64, room: f64, side: f64| wanted.min(room.max(1.0)) / side;
        let across = least(
            width,
            self.width - offsets.left - offsets.right,
            bounds.max_x - bounds.min_x,
        );
        let down = least(
            height,
            self.height - offsets.top - offsets.bottom,
            bounds.max_y - bounds.min_y,
        );
        let zoom = across.max(down);
        let target = if zoom.is_finite() && zoom > fit.scale {
            let zoom = crate::camera::normalize_zoom(zoom);
            crate::camera::camera_centred_on(bounds, self.width, self.height, offsets, zoom)
        } else {
            fit
        };
        if target != self.camera_target() {
            self.animate_camera_to(target, CAMERA_ZOOM_MS);
        }
        true
    }

    /// The three fits' shared body: `getCommonBounds` of the selection when asked and
    /// there is one, else of every element — `[0, 0, 0, 0]` on an empty board, as the
    /// oracle's is, but for the fit that fills — through `zoomToFitBounds` into the room. Eased where the oracle
    /// jumps, like every discrete camera move here ([`CAMERA_ZOOM_MS`]).
    fn fit_to_view(&mut self, selection: bool, fit: crate::ViewportFit) {
        let selected = if selection {
            self.get_selected_elements()
        } else {
            Vec::new()
        };
        let (bounds, natural) = if selected.is_empty() {
            (
                crate::scene::scene_outline_bounds(self.scene.iter_ordered()),
                crate::scene::natural_zoom(self.scene.iter_ordered()),
            )
        } else {
            (
                crate::scene::scene_outline_bounds(selected.iter()),
                crate::scene::natural_zoom(selected.iter()),
            )
        };
        let origin = (fit != crate::ViewportFit::Contain).then_some(WorldBounds {
            min_x: 0.0,
            min_y: 0.0,
            max_x: 0.0,
            max_y: 0.0,
        });
        if let Some(bounds) = bounds.or(origin) {
            self.fit_bounds(bounds, natural, fit);
        }
    }

    /// Eases the camera to where `bounds` fits the room ([`Self::room_offsets`]).
    fn fit_bounds(&mut self, bounds: WorldBounds, natural: f64, fit: crate::ViewportFit) {
        let target = crate::zoom_to_fit_bounds_at(
            bounds,
            self.width,
            self.height,
            self.room_offsets(),
            fit,
            natural,
        );
        self.animate_camera_to(target, CAMERA_ZOOM_MS);
    }

    /// Brings the element `id` — a scene's frame — or, for `None`, what is selected to
    /// where nothing of the host's covers it ([`Self::set_viewport_offsets`]): before a
    /// scene is played or a thing previewed, and as a phone's sheet opens over the board.
    /// How long the camera takes to get there, in milliseconds, for a host that waits for
    /// it: nothing when it does not move, or jumps.
    ///
    /// **What is already wholly in sight does not move**, whatever its size or place: a
    /// person who put it there is not taken elsewhere. It is judged where the camera is
    /// going, so asking twice is asking once. Fitted as Shift+2 fits, no closer than 100%.
    /// Bigger than the room at this zoom, it is zoomed out to hold it.
    pub fn show_in_room(&mut self, id: Option<&str>) -> f64 {
        let (bounds, natural) = match id {
            Some(id) => {
                let Some(shown) = self.scene.get(id).filter(|element| !element.is_deleted) else {
                    return 0.0;
                };
                let shown = std::slice::from_ref(shown);
                (
                    crate::scene::scene_outline_bounds(shown.iter()),
                    crate::scene::natural_zoom(shown.iter()),
                )
            }
            None => {
                let selected = self.get_selected_elements();
                (
                    crate::scene::scene_outline_bounds(selected.iter()),
                    crate::scene::natural_zoom(selected.iter()),
                )
            }
        };
        let Some(bounds) = bounds else {
            return 0.0;
        };
        let camera = self.camera_anim.map_or(self.camera, |anim| anim.to);
        let ui = self.viewport_offsets;
        let from = crate::world_to_screen(camera, bounds.min_x, bounds.min_y);
        let to = crate::world_to_screen(camera, bounds.max_x, bounds.max_y);
        // Half a pixel: a fit that landed on the edge of the room is in it.
        let hair = 0.5;
        if from.x >= ui.left - hair
            && from.y >= ui.top - hair
            && to.x <= self.width - ui.right + hair
            && to.y <= self.height - ui.bottom + hair
        {
            return self
                .camera_anim
                .map_or(0.0, |anim| (anim.end_ms - self.now_ms).max(0.0));
        }
        self.fit_bounds(bounds, natural, crate::ViewportFit::ScaleDown);
        self.camera_anim
            .map_or(0.0, |anim| (anim.end_ms - self.now_ms).max(0.0))
    }

    /// The scene a person is looking at: the frame that is most of what is seen, and most
    /// of which is seen — the largest share the two have in common (what both hold over
    /// what either does), so that a frame holding the whole board does not win over the
    /// scene that fills the screen, nor a sliver of a small one. The first of two alike;
    /// `None` when no frame is in sight.
    ///
    /// What is seen is what the host's chrome leaves ([`Self::set_viewport_offsets`]), and
    /// a camera on its way is judged where it is going, as [`Self::show_in_room`] does.
    pub fn scene_in_view(&self) -> Option<String> {
        let camera = self.camera_anim.map_or(self.camera, |anim| anim.to);
        let ui = self.viewport_offsets;
        let (left, top) = (ui.left, ui.top);
        let (right, bottom) = (self.width - ui.right, self.height - ui.bottom);
        let seen = (right - left).max(0.0) * (bottom - top).max(0.0);
        let mut best: Option<(f64, &str)> = None;
        for frame in self.scene.iter_ordered() {
            if frame.is_deleted || !crate::scene::is_frame(frame) {
                continue;
            }
            let Some(bounds) = crate::scene::scene_outline_bounds(std::iter::once(frame)) else {
                continue;
            };
            let from = crate::world_to_screen(camera, bounds.min_x, bounds.min_y);
            let to = crate::world_to_screen(camera, bounds.max_x, bounds.max_y);
            let width = to.x.min(right) - from.x.max(left);
            let height = to.y.min(bottom) - from.y.max(top);
            if width <= 0.0 || height <= 0.0 {
                continue;
            }
            let shared = width * height;
            let share = shared / (seen + (to.x - from.x) * (to.y - from.y) - shared);
            if best.is_none_or(|(most, _)| share > most) {
                best = Some((share, frame.id.as_str()));
            }
        }
        best.map(|(_, id)| id.to_owned())
    }

    fn animate_camera_to(&mut self, target: Camera, duration_ms: f64) {
        if target == self.camera {
            return;
        }
        if self.reduced_motion {
            self.set_camera(target);
            return;
        }
        self.camera_anim = Some(CameraAnim {
            from: self.camera,
            to: target,
            start_ms: self.now_ms,
            end_ms: self.now_ms + duration_ms,
        });
        self.request_draw();
    }

    /// Advances an in-flight camera move, if any. Called from `set_now` every
    /// frame the host owes one — `needs_frame` answers `true` for as long as this holds
    /// `Some`, so the host's loop keeps ticking until the ease finishes.
    ///
    /// On its way the camera is in motion, as under a wheel, except in a show. Where it lands
    /// it is at rest at once: the frame it lands on is the settled one.
    pub(crate) fn tick_camera_anim(&mut self, now_ms: f64) {
        let Some(anim) = self.camera_anim else {
            return;
        };
        let span = (anim.end_ms - anim.start_ms).max(1.0);
        let t = ((now_ms - anim.start_ms) / span).clamp(0.0, 1.0);
        self.set_camera(crate::interpolate_camera(anim.from, anim.to, ease_out(t)));
        if t >= 1.0 {
            self.camera_anim = None;
            self.motion_until = now_ms;
        } else if !self.playing {
            self.bump_motion();
        }
    }

    pub fn content_in_view(&self) -> bool {
        let view = crate::visible_world_rect(self.camera, self.width, self.height);
        let meets = |bounds: &WorldBounds| {
            bounds.min_x <= view.max_x
                && bounds.max_x >= view.min_x
                && bounds.min_y <= view.max_y
                && bounds.max_y >= view.min_y
        };
        // A box that meets the view goes on meeting it whatever is added to it.
        let content = self.scene.bounds_until(meets);
        content.is_none_or(|bounds| meets(&bounds))
    }
}

/// A picked size, written where it means something (`getBaseFontSizeUpdate`,
/// `packages/element/src/stickyNote.ts@1118751f:415-423`): a note's label takes it as the
/// ceiling its fit shrinks below, clamped; any other text as its size.
pub(super) fn set_user_font_size(text: &mut DrawElement, size: f64, sticky: bool) {
    if sticky {
        text.base_font_size = Some(crate::scene::sticky::normalize_sticky_font_size_at(
            size,
            crate::text::layout::unit_of(text),
        ));
    } else {
        text.font_size = Some(size);
    }
}
