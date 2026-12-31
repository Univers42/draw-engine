//! The eraser in Cut mode: what is under the ring goes, and the rest stays as pieces.
//!
//! Beyond the oracle, whose eraser takes elements whole (`eraser/index.ts@1118751f`); the
//! owner's decision, `docs/reference/eraser.md` in the host repository.
//!
//! It keeps the contract marking has (`eraser.rs`): **nothing in the document changes
//! until the release.** While the button is down, what the sweep has cut is session state
//! beside the scene — for each element touched, the pieces left of it — and the painter
//! is handed those pieces in place of the element (`frame.rs`). Releasing writes them as
//! one step. Escape, another tool, or a peer taking hold of the element lets them go, and
//! there is nothing to restore because nothing was written; nor is anything sent to
//! anyone mid-sweep.
//!
//! The geometry is not here. `scene/path_cut.rs` takes a capsule out of a path and
//! `scene/shape_path.rs` turns elements into paths and back; this file only decides which
//! elements a sweep may cut, keeps the session, and commits it.

use std::collections::{HashMap, HashSet};

use crate::camera::Point;
use crate::engine::types::Notice;
use crate::engine::DrawEngine;
use crate::scene::clip::{carve, CarveOptions, Region};
use crate::scene::element::{new_element_id, rand_int, DrawElement};
use crate::scene::path_cut::{
    crossings, cut_path, point_at, self_crossings, split_ranges, swept_ranges, trimmed_ranges,
    Boundary, Capsule, PathPiece,
};
use crate::scene::shape_path::{
    area_elements, cut_class, has_visible_stroke, piece_element, pieces_of, regions_of,
    resolve_pieces, CutClass,
};
use crate::scene::{element_overlaps_frame, needs_frame_clip};
use crate::selection::linear::path_point_at_fraction;

/// A piece shorter than this many screen pixels is debris, whatever its stroke.
const DEBRIS_PX: f64 = 3.0;

/// How far, in screen pixels, a chord of the ring's round end may stray from the arc
/// when an area is carved. A quarter of a pixel: nobody sees it, and a round end is a
/// handful of points.
const CARVE_ERROR_PX: f64 = 0.25;

/// An island or a hole smaller than this many square screen pixels is dust.
const DUST_PX2: f64 = 1.0;

/// The most points what is left of one carved area may have: what any element the
/// eraser writes may. A carve that would go past it is refused — the area stays as it
/// was for that stretch of the sweep — rather than written as a scene the server will
/// not take.
const CARVE_MAX_POINTS: usize = crate::scene::shape_path::MAX_PIECE_POINTS;

/// What a sweep has left of one element: its strokes as runs, and its area as regions.
/// A stroke, a line or a hollow shape has only runs; a filled one has regions, and runs
/// for whatever is drawn inside its silhouette.
struct Left {
    pieces: Vec<PathPiece>,
    areas: Vec<Region>,
}

/// What a sweep has left of one element so far.
pub(crate) struct CutEntry {
    /// The element's version when the sweep first touched it. A cut is of *that* element:
    /// if it has changed since — a peer's patch — the cut is let go rather than written
    /// over what they did.
    stamp: (u32, u32),
    left: Left,
    /// What is left, as elements, as the release will write them — except that every
    /// one carries the source's id until then, so the painter draws them all as the
    /// element they are standing in for.
    preview: Vec<DrawElement>,
    /// Which of `preview` keeps the id for good.
    keeper: usize,
    /// Its label goes too: it was out of sight, and would not be on what is left.
    label_goes: bool,
}

/// The cut in progress: by element id. Empty between sweeps.
#[derive(Default)]
pub(crate) struct CutSession {
    entries: HashMap<String, CutEntry>,
    /// How many times this sweep a carve was refused and the area left as it was
    /// (`ClipFailure`). For the debug snapshot: a sweep that seems to skip is this.
    refused: usize,
    /// The sweep has touched something it takes no part of ([`Notice::EraseTakesNoPart`]).
    passed: bool,
}

impl CutSession {
    pub(crate) fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub(crate) fn ids(&self) -> impl Iterator<Item = &String> {
        self.entries.keys()
    }

    /// The pieces painted in place of `id`, if the sweep has cut it: none at all when it
    /// has taken the whole of it.
    pub(crate) fn preview_of(&self, id: &str) -> Option<&[DrawElement]> {
        self.entries.get(id).map(|entry| entry.preview.as_slice())
    }
}

/// One element as a trim sees it: what it is, its strokes as they stand this moment of
/// the sweep, and the edges of its area — which bound a trim and are never trimmed.
struct OnBoard<'a> {
    element: &'a DrawElement,
    strokes: Vec<PathPiece>,
    edges: Vec<Vec<Point>>,
}

fn boxes_overlap(a: [f64; 4], b: [f64; 4]) -> bool {
    a[0] <= b[2] && a[2] >= b[0] && a[1] <= b[3] && a[3] >= b[1]
}

fn bounds_of(ring: &[Point]) -> [f64; 4] {
    ring.iter().fold(
        [
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ],
        |[min_x, min_y, max_x, max_y], p| {
            [
                min_x.min(p.x),
                min_y.min(p.y),
                max_x.max(p.x),
                max_y.max(p.y),
            ]
        },
    )
}

/// Whether a trim takes a stretch of it: a fill has none.
fn trimmable(class: Option<CutClass>) -> bool {
    matches!(class, Some(CutClass::Path | CutClass::Outline))
}

/// What is left of an element, as the elements the release will write, and which of
/// them keeps its id: the largest region of an area, or what [`resolve_pieces`] says of
/// strokes.
fn resolve(source: &DrawElement, left: &Left) -> (Vec<DrawElement>, usize) {
    if cut_class(source) != Some(CutClass::Area) {
        return resolve_pieces(source, &left.pieces);
    }
    let mut elements = area_elements(source, &left.areas);
    // What was drawn inside the silhouette is a stroke of its own now, and no fill.
    elements.extend(left.pieces.iter().map(|piece| {
        let mut stroke = piece_element(source, piece);
        stroke.background_color = "transparent".into();
        stroke
    }));
    (elements, 0)
}

impl DrawEngine {
    /// Takes one capsule out of what is left of an element. `None` when it touched
    /// nothing. The second answer is how many carves were refused.
    fn cut_left(
        &self,
        source: &DrawElement,
        left: &Left,
        from: Point,
        to: Point,
    ) -> (Option<Left>, usize) {
        let reach = self.eraser_reach();
        let scale = self.camera.scale;
        let half_stroke = source.stroke_width / 2.0;
        let stroke = Capsule {
            a: from,
            b: to,
            radius: reach + half_stroke,
        };
        let swept = stroke.bounds();
        let min_len = source.stroke_width.max(DEBRIS_PX / scale);
        let mut cut = false;

        let mut pieces = Vec::with_capacity(left.pieces.len() + 1);
        for piece in &left.pieces {
            let parts = boxes_overlap(piece.bounds(), swept)
                .then(|| cut_path(piece, &stroke, min_len))
                .flatten();
            match parts {
                Some(parts) => {
                    cut = true;
                    pieces.extend(parts);
                }
                None => pieces.push(piece.clone()),
            }
        }

        // An area's edge is where its fill stops. With a stroke on it, the stroke's ink
        // reaches half its width further, and the new edge is cut that much wider so the
        // ink of what is left stops at the ring, as a stroke's does.
        let fill = Capsule {
            radius: if has_visible_stroke(source) {
                reach + half_stroke
            } else {
                reach
            },
            ..stroke
        };
        let options = CarveOptions {
            max_error: CARVE_ERROR_PX / scale,
            min_area: DUST_PX2 / (scale * scale),
            max_points: CARVE_MAX_POINTS,
        };
        let mut refused = 0;
        let mut areas = Vec::with_capacity(left.areas.len() + 1);
        for region in &left.areas {
            if !boxes_overlap(bounds_of(&region.outer), fill.bounds()) {
                areas.push(region.clone());
                continue;
            }
            match carve(region, &fill, &options) {
                Ok(Some(parts)) => {
                    cut = true;
                    areas.extend(parts);
                }
                Ok(None) => areas.push(region.clone()),
                // It could not tell, so it changes nothing: see `clip.rs`.
                Err(_) => {
                    refused += 1;
                    areas.push(region.clone());
                }
            }
        }
        (cut.then_some(Left { pieces, areas }), refused)
    }

    /// Remembers that the sweep went over something it takes no part of, `whole` saying of
    /// which kinds that is. Not what is locked or held: neither is the eraser's at all. Nor
    /// what its frame cuts off there: nobody sees it, and to them it is bare paper.
    fn note_passed(&mut self, from: Point, to: Point, whole: impl Fn(Option<CutClass>) -> bool) {
        if self.cutting.passed {
            return;
        }
        let reach = self.eraser_reach();
        let previews = self.previews();
        let passed = self.scene.iter_ordered().any(|element| {
            !element.is_deleted
                && whole(cut_class(element))
                && !self.untouchable(element)
                && crate::segment_hits_element(element, from, to, reach)
                && self.hits_in_sight(element, from, to, reach, &previews)
        });
        self.cutting.passed = passed;
    }

    /// The part of the sweep from `from` to `to` that may cut `element`: all of it, or, for
    /// one its frame cuts off, what is within the ring's reach of the part in sight — and
    /// `None` when it touches nothing of that part. Past the edge the board is bare paper to
    /// the person sweeping it, and nothing would show what had been cut there.
    fn sweep_in_sight<'a>(
        &'a self,
        element: &DrawElement,
        from: Point,
        to: Point,
        previews: &HashMap<&'a str, &'a DrawElement>,
    ) -> Option<(Point, Point)> {
        let ink = self.eraser_reach() + element.stroke_width / 2.0;
        if !crate::scene::geometry::segment_box_overlaps(from, to, element, ink) {
            return Some((from, to));
        }
        let Some(frame) = self.frame_cutting(element, false, previews) else {
            return Some((from, to));
        };
        // A path's half stroke is counted for it.
        let reach = if crate::scene::is_point_based(element) {
            self.eraser_reach()
        } else {
            ink
        };
        if !self.hits_in_sight(element, from, to, reach, previews) {
            return None;
        }
        let seen = crate::scene::frame_clip_bounds(frame);
        let near = crate::camera::WorldBounds {
            min_x: seen.min_x - ink,
            min_y: seen.min_y - ink,
            max_x: seen.max_x + ink,
            max_y: seen.max_y + ink,
        };
        crate::scene::geometry::clip_segment(from, to, &near)
    }

    /// The entry for what a sweep has `left` of `element`, without the pieces that would come
    /// into sight by being cut off.
    ///
    /// A frame cuts off what crosses its edge, and paints whole a child of its that lies
    /// wholly outside (`scene/frame.rs` › `needs_frame_clip`). So a stroke that runs off
    /// the scene, cut at the edge, left its hidden end as a piece painted whole: erasing made
    /// ink appear, and while the button was still down, since the pieces are what is
    /// painted. Such a piece goes with the cut, and one undo brings the whole stroke back.
    /// None left: the element goes, as one the sweep covered does. A thing already painted
    /// whole out there had nothing hidden, and keeps every piece.
    ///
    /// ponytail: a piece is in the frame by its path and not by its ink, as the clip itself is
    /// judged, so a wide stroke cut just inside the edge can lose the sliver of its width that
    /// still showed there.
    fn entry_of<'a>(
        &'a self,
        element: &DrawElement,
        mut left: Left,
        previews: &HashMap<&'a str, &'a DrawElement>,
    ) -> CutEntry {
        let frame = self.frame_cutting(element, false, previews);
        let mut label_goes = false;
        if let Some(frame) = frame {
            let seen = |piece: &DrawElement| element_overlaps_frame(piece, frame);
            left.pieces
                .retain(|piece| seen(&piece_element(element, piece)));
            left.areas.retain(|region| {
                area_elements(element, std::slice::from_ref(region))
                    .iter()
                    .any(seen)
            });
        }
        let (mut preview, keeper) = resolve(element, &left);
        if let Some(frame) = frame {
            label_goes = self.label_was_hidden(element, preview.get(keeper), frame);
            if let Some(kept) = preview.get_mut(keeper).filter(|_| label_goes) {
                kept.bound_text_id = None;
                kept.label_position = None;
            }
        }
        CutEntry {
            stamp: (element.version, element.version_nonce),
            left,
            preview,
            keeper,
            label_goes,
        }
    }

    /// Whether the label of `element`, which `frame` cuts off, was out of sight and would be
    /// brought into it by the cut. An arrow's stays hidden while `kept`, the piece it is on,
    /// is itself cut off, and is at the middle of its own point; a shape's is let go of as free
    /// text where it stood, and is hidden when none of it is in the frame.
    fn label_was_hidden(
        &self,
        element: &DrawElement,
        kept: Option<&DrawElement>,
        frame: &DrawElement,
    ) -> bool {
        let Some(label) = element
            .bound_text_id
            .as_ref()
            .and_then(|id| self.scene.get(id))
            .filter(|label| !label.is_deleted)
        else {
            return false;
        };
        if !crate::scene::is_point_based(element) {
            return !element_overlaps_frame(label, frame);
        }
        let seen = crate::scene::frame_clip_bounds(frame);
        let at = path_point_at_fraction(element, element.label_fraction().unwrap_or(0.5));
        at.is_some_and(|at| crate::scene::geometry::clip_segment(at, at, &seen).is_none())
            && kept.is_some_and(|kept| !needs_frame_clip(kept, frame))
    }

    /// Cuts everything the sweep from `from` to `to` passes over — in the session, not in
    /// the document.
    ///
    /// **The ink, not the centre line.** A stroke carries half its width either side of
    /// its path, so the path is cut where that ink would still be inside the ring: what
    /// is left stops at the ring's edge, round cap and all.
    ///
    /// **Only what it touches.** No group, no frame's contents, no label: those go
    /// together when an element is *taken*, and a cut takes none.
    ///
    /// **A shape is a shape until the ring lands on it.** A sweep through the empty
    /// middle of an outline cuts nothing and the rectangle stays a rectangle; only an
    /// element the sweep has actually cut is in the session at all.
    ///
    /// ponytail: an element is first found by the box of its points, as the hit test
    /// finds it (`segment_hits_element`). A curve bulges a little past that box, so a
    /// sweep that only grazes the outside of a bow can pass without cutting it.
    pub(crate) fn cut_along(&mut self, from: Point, to: Point) {
        let reach = self.eraser_reach();
        self.note_passed(from, to, |class| class.is_none());
        let previews = self.previews();
        let mut changes: Vec<(String, Option<CutEntry>)> = Vec::new();
        let mut refused = 0;
        for element in self.scene.iter_ordered().filter(|el| !el.is_deleted) {
            let existing = self.cutting.entries.get(&element.id);
            let stamp = (element.version, element.version_nonce);
            let let_go = existing.is_some_and(|entry| entry.stamp != stamp);
            if let_go || self.untouchable(element) || cut_class(element).is_none() {
                if existing.is_some() {
                    changes.push((element.id.clone(), None));
                }
                continue;
            }
            let Some((from, to)) = self.sweep_in_sight(element, from, to, &previews) else {
                continue;
            };
            let (left, failed) = match existing {
                Some(entry) => self.cut_left(element, &entry.left, from, to),
                None => {
                    let within = reach + element.stroke_width / 2.0;
                    if !crate::scene::geometry::segment_box_overlaps(from, to, element, within) {
                        continue;
                    }
                    let whole = Left {
                        pieces: pieces_of(element),
                        areas: regions_of(element),
                    };
                    self.cut_left(element, &whole, from, to)
                }
            };
            refused += failed;
            let Some(left) = left else {
                continue;
            };
            let entry = self.entry_of(element, left, &previews);
            changes.push((element.id.clone(), Some(entry)));
        }
        self.cutting.refused += refused;
        if changes.is_empty() {
            return;
        }
        for (id, entry) in changes {
            match entry {
                Some(entry) => {
                    self.cutting.entries.insert(id, entry);
                }
                None => {
                    self.cutting.entries.remove(&id);
                }
            }
        }
        self.request_draw();
    }

    /// What `element` is to a trim, as it stands this moment of the sweep: its strokes —
    /// what is left of them, if the sweep has already been at it — and the edges of its
    /// area, which bound a trim and are never trimmed.
    fn strokes_now(&self, element: &DrawElement) -> (Vec<PathPiece>, Vec<Vec<Point>>) {
        let (pieces, areas) = match self.cutting.entries.get(&element.id) {
            Some(entry) => (entry.left.pieces.clone(), entry.left.areas.clone()),
            None => (pieces_of(element), regions_of(element)),
        };
        let edges = areas
            .into_iter()
            .flat_map(|region| std::iter::once(region.outer).chain(region.holes))
            .map(|mut ring| {
                ring.extend(ring.first().copied());
                ring
            })
            .collect();
        (pieces, edges)
    }

    /// Trims every stroke the sweep from `from` to `to` touches back to the crossings
    /// either side of where it was touched — in the session, like a cut.
    ///
    /// The stretch that goes is the one a person points at: the overhang past a
    /// junction, the span between two lines. It ends where the stroke **meets** another
    /// stroke, the edge of a filled shape, or itself; with nothing met on a side it runs
    /// to the end, and a stroke nothing crosses goes whole.
    ///
    /// **What bounds is not what is trimmed.** Anything drawn can stop a trim — a locked
    /// line, one a peer holds, the edge of a fill — and only strokes and the outlines of
    /// hollow shapes are trimmed. A fill is not: it has no stretch between crossings.
    /// Nothing stops one where its frame hides it: a trim that stopped there would stop short at nothing
    /// anybody sees ([`Self::in_sight_at`]).
    ///
    /// **A junction is where the ink meets.** A line drawn up to another ends on its ink,
    /// short of its centre line, so the end of a stroke within the two half-widths and a
    /// pixel of another counts as meeting it (`path_cut::crossings`).
    ///
    /// ponytail: a trim reads the board once per move, as it was before that move. Two
    /// strokes trimmed by one move each see the other whole, so a stretch can end at a
    /// crossing with something that same move took away. The next move sees what is left.
    pub(crate) fn trim_along(&mut self, from: Point, to: Point) {
        let reach = self.eraser_reach();
        self.note_passed(from, to, |class| !trimmable(class));
        let previews = self.previews();
        let pixel = 1.0 / self.camera.scale;
        // Every stroke on the board, as it stands.
        let board: Vec<OnBoard<'_>> = self
            .scene
            .iter_ordered()
            .filter(|el| !el.is_deleted && cut_class(el).is_some())
            .map(|element| {
                let (strokes, edges) = self.strokes_now(element);
                OnBoard {
                    element,
                    strokes,
                    edges,
                }
            })
            .collect();

        let mut changes: Vec<(String, CutEntry)> = Vec::new();
        for (index, drawn) in board.iter().enumerate() {
            let (element, pieces) = (drawn.element, &drawn.strokes);
            if !trimmable(cut_class(element)) || self.untouchable(element) {
                continue;
            }
            let stamp = (element.version, element.version_nonce);
            if self
                .cutting
                .entries
                .get(&element.id)
                .is_some_and(|entry| entry.stamp != stamp)
            {
                continue;
            }
            let Some((from, to)) = self.sweep_in_sight(element, from, to, &previews) else {
                continue;
            };
            let half_width = element.stroke_width / 2.0;
            let ring = Capsule {
                a: from,
                b: to,
                radius: reach + half_width,
            };
            let min_len = element.stroke_width.max(DEBRIS_PX * pixel);
            let mut left: Vec<PathPiece> = Vec::with_capacity(pieces.len());
            let mut trimmed = false;
            for (own, piece) in pieces.iter().enumerate() {
                let touched = if boxes_overlap(piece.bounds(), ring.bounds()) {
                    swept_ranges(piece, &ring)
                } else {
                    Vec::new()
                };
                let Some(&(start, end)) = touched.first() else {
                    left.push(piece.clone());
                    continue;
                };
                let (flat, _) = piece.flattened();
                let mut met = self_crossings(piece);
                for (other, bounding) in board.iter().enumerate() {
                    let other_half = bounding.element.stroke_width / 2.0;
                    let near = half_width + other_half + pixel;
                    let paths = bounding
                        .strokes
                        .iter()
                        .enumerate()
                        .filter(|(its, _)| other != index || *its != own)
                        .map(|(_, stroke)| Boundary {
                            path: stroke.flattened().0,
                            closed: stroke.closed,
                            half_width: other_half,
                        })
                        .chain(bounding.edges.iter().map(|edge| Boundary {
                            path: edge.clone(),
                            closed: true,
                            half_width: 0.0,
                        }));
                    for boundary in paths {
                        met.extend(crossings(piece, &boundary, near).into_iter().filter(|at| {
                            let at = point_at(&flat, *at);
                            self.in_sight_at(bounding.element, at, false, &previews)
                        }));
                    }
                }
                let kept = trimmed_ranges(piece, (start + end) / 2.0, &met);
                left.extend(split_ranges(piece, &kept, min_len));
                trimmed = true;
            }
            if !trimmed {
                continue;
            }
            let left = Left {
                pieces: left,
                areas: Vec::new(),
            };
            changes.push((element.id.clone(), self.entry_of(element, left, &previews)));
        }
        if changes.is_empty() {
            return;
        }
        for (id, entry) in changes {
            self.cutting.entries.insert(id, entry);
        }
        self.request_draw();
    }

    /// Writes the cut: each element the sweep touched becomes its pieces, as one step.
    ///
    /// One piece is the element — it keeps the id (`resolve_pieces` says which) — and the
    /// others are new elements placed directly above it, so the pieces sit where the
    /// element sat in the stack. They are in its group and its frame because they are
    /// copies of it, and the frame is kept as copied rather than judged again by where
    /// each piece landed; one that landed wholly outside it, out of what was hidden, is not
    /// among them ([`Self::entry_of`]). An element the sweep covered entirely is deleted, with its
    /// label, exactly as the eraser deletes in Object mode.
    pub(super) fn commit_cut(&mut self) {
        let mut session = std::mem::take(&mut self.cutting);
        if session.is_empty() {
            if session.passed {
                self.events.notice = Some(Notice::EraseTakesNoPart);
            }
            return;
        }
        // In the order of the scene, so the same sweep writes the same document.
        let order: Vec<String> = self
            .scene
            .iter_ordered()
            .filter(|el| session.entries.contains_key(&el.id))
            .map(|el| el.id.clone())
            .collect();
        let now = self.now_ms;
        let mut created: Vec<String> = Vec::new();
        let mut labels: Vec<String> = Vec::new();
        let mut doomed: HashSet<String> = HashSet::new();
        // Shapes that are lines now. An arrow holds a shape, and a line is not something
        // an arrow can hold, so what was bound to them is let go of with the deleted.
        let mut no_longer_shapes: HashSet<String> = HashSet::new();
        let mut written = false;
        for id in order {
            let Some(entry) = session.entries.remove(&id) else {
                continue;
            };
            // Asked again at the release: a peer may have taken or changed it since the
            // last move, and what they did is not to be written over.
            let still_ours = self.scene.get(&id).is_some_and(|source| {
                !source.is_deleted
                    && !self.untouchable(source)
                    && (source.version, source.version_nonce) == entry.stamp
            });
            if !still_ours {
                continue;
            }
            if entry.preview.is_empty() {
                doomed.insert(id);
                continue;
            }
            if entry.label_goes {
                self.original_container_heights.remove(&id);
                let label = self.scene.get(&id).and_then(|el| el.bound_text_id.clone());
                doomed.extend(label);
            } else {
                self.free_label_of_cut_shape(&id);
            }
            if self
                .scene
                .get(&id)
                .is_some_and(|source| !crate::scene::is_point_based(source))
            {
                no_longer_shapes.insert(id.clone());
            }
            let mut above: Vec<String> = Vec::new();
            for (index, mut piece) in entry.preview.into_iter().enumerate() {
                if index == entry.keeper {
                    labels.extend(piece.bound_text_id.clone());
                } else {
                    piece.id = new_element_id();
                    piece.version = 1;
                    piece.version_nonce = rand_int();
                    piece.updated = now;
                    above.push(piece.id.clone());
                }
                self.scene.put(piece);
            }
            self.scene.place_above(&above, &id);
            created.extend(above);
            written = true;
        }

        if !doomed.is_empty() || !no_longer_shapes.is_empty() {
            let gone: Vec<String> = doomed
                .iter()
                .filter_map(|id| self.scene.get(id))
                .filter_map(|el| el.bound_text_id.clone())
                .collect();
            doomed.extend(gone);
            // Let go of, not re-routed: the arrow stays exactly where it was.
            let let_go: HashSet<String> = doomed.union(&no_longer_shapes).cloned().collect();
            crate::scene::binding::release_bindings_to_removed(&mut self.scene, &let_go);
            for id in &doomed {
                if self.scene.get(id).is_some_and(|el| !el.is_deleted) {
                    self.scene.remove(id, now);
                    written = true;
                }
            }
        }
        if !written {
            self.request_draw();
            return;
        }
        // A label stays where it was on the board; its arrow is shorter now, so the gap
        // the arrow leaves for it and the wrap it was given are worked out again.
        self.rewrap_linear_labels(labels);
        for id in &created {
            self.made_from(id, super::pieces::MadeFrom::Itself);
        }
        self.push_history_keeping_frames(&created);
        self.request_draw();
    }

    /// A shape about to be written as lines lets go of its label: a line cannot hold one.
    /// The label becomes free text where it stood, exactly as "Unbind text" leaves it
    /// (`bound_text.rs`). Nothing happens for a line or an arrow, whose label stays on a
    /// piece of it.
    fn free_label_of_cut_shape(&mut self, id: &str) {
        let Some(shape) = self.scene.get(id).cloned() else {
            return;
        };
        if crate::scene::is_point_based(&shape) {
            return;
        }
        let Some(label) = shape
            .bound_text_id
            .as_ref()
            .and_then(|label| self.scene.get(label))
            .cloned()
        else {
            return;
        };
        let freed = self.freed_label(&shape, label);
        self.original_container_heights.remove(id);
        self.scene.put(freed);
    }

    /// Lets the cut in progress go without writing any of it — Escape, another tool, a
    /// press that begins a new sweep.
    pub(super) fn clear_cutting(&mut self) {
        let showing = !self.cutting.is_empty();
        self.cutting = CutSession::default();
        if showing {
            self.request_draw();
        }
    }

    /// Lets go of what a peer has taken hold of since the sweep cut it, as every gesture
    /// lets go of what someone else takes (`peers.rs`).
    pub(crate) fn release_held_cuts(&mut self) {
        let before = self.cutting.entries.len();
        let held = &self.held;
        self.cutting.entries.retain(|id, _| !held.contains_key(id));
        if self.cutting.entries.len() != before {
            self.refresh_live();
            self.request_draw();
        }
    }

    /// What the cut in progress has left of each element it touched: `(id, pieces,
    /// points)`, sorted by id — a piece being a run of stroke or a region of area. Empty
    /// between sweeps. For tests and the debug snapshot.
    pub fn cut_preview(&self) -> Vec<(String, usize, usize)> {
        let mut preview: Vec<(String, usize, usize)> = self
            .cutting
            .entries
            .iter()
            .map(|(id, entry)| {
                let left = &entry.left;
                let points = left
                    .pieces
                    .iter()
                    .map(|piece| piece.points.len())
                    .chain(left.areas.iter().map(Region::points))
                    .sum();
                (id.clone(), left.pieces.len() + left.areas.len(), points)
            })
            .collect();
        preview.sort();
        preview
    }

    /// How many times the sweep in progress had a carve refused and left the area as it
    /// was. Nought between sweeps.
    pub fn carves_refused(&self) -> usize {
        self.cutting.refused
    }
}
