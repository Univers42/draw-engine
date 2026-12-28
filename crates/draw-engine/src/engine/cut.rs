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
use crate::engine::DrawEngine;
use crate::scene::element::{new_element_id, rand_int, DrawElement};
use crate::scene::path_cut::{cut_path, Capsule, PathPiece};
use crate::scene::shape_path::{cut_class, pieces_of, resolve_pieces};

/// A piece shorter than this many screen pixels is debris, whatever its stroke.
const DEBRIS_PX: f64 = 3.0;

/// What a sweep has left of one element so far.
pub(crate) struct CutEntry {
    /// The element's version when the sweep first touched it. A cut is of *that* element:
    /// if it has changed since — a peer's patch — the cut is let go rather than written
    /// over what they did.
    stamp: (u32, u32),
    pieces: Vec<PathPiece>,
    /// The pieces as elements, as the release will write them — except that every one
    /// carries the source's id until then, so the painter draws them all as the element
    /// they are standing in for.
    preview: Vec<DrawElement>,
    /// Which of `preview` keeps the id for good.
    keeper: usize,
}

/// The cut in progress: by element id. Empty between sweeps.
#[derive(Default)]
pub(crate) struct CutSession {
    entries: HashMap<String, CutEntry>,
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

fn boxes_overlap(a: [f64; 4], b: [f64; 4]) -> bool {
    a[0] <= b[2] && a[2] >= b[0] && a[1] <= b[3] && a[3] >= b[1]
}

impl DrawEngine {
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
    /// ponytail: an element is first found by the box of its points, as the hit test
    /// finds it (`segment_hits_element`). A curve bulges a little past that box, so a
    /// sweep that only grazes the outside of a bow can pass without cutting it.
    pub(crate) fn cut_along(&mut self, from: Point, to: Point) {
        let reach = self.eraser_reach();
        let debris = DEBRIS_PX / self.camera.scale;
        let mut changes: Vec<(String, Option<CutEntry>)> = Vec::new();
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
            let capsule = Capsule {
                a: from,
                b: to,
                radius: reach + element.stroke_width / 2.0,
            };
            let min_len = element.stroke_width.max(debris);
            let pieces = match existing {
                Some(entry) => {
                    let swept = capsule.bounds();
                    let mut next = Vec::with_capacity(entry.pieces.len() + 1);
                    let mut cut = false;
                    for piece in &entry.pieces {
                        let parts = boxes_overlap(piece.bounds(), swept)
                            .then(|| cut_path(piece, &capsule, min_len))
                            .flatten();
                        match parts {
                            Some(parts) => {
                                cut = true;
                                next.extend(parts);
                            }
                            None => next.push(piece.clone()),
                        }
                    }
                    if !cut {
                        continue;
                    }
                    next
                }
                None => {
                    if !crate::scene::geometry::segment_box_overlaps(
                        from,
                        to,
                        element,
                        capsule.radius,
                    ) {
                        continue;
                    }
                    // A shape is several runs — its silhouette, and what is drawn inside
                    // it. Untouched until the ring lands on one of them: a sweep through
                    // the empty middle of an outline cuts nothing, and the shape stays a
                    // shape.
                    let mut next = Vec::new();
                    let mut cut = false;
                    for piece in pieces_of(element) {
                        match cut_path(&piece, &capsule, min_len) {
                            Some(parts) => {
                                cut = true;
                                next.extend(parts);
                            }
                            None => next.push(piece),
                        }
                    }
                    if !cut {
                        continue;
                    }
                    next
                }
            };
            let (preview, keeper) = resolve_pieces(element, &pieces);
            let entry = CutEntry {
                stamp,
                pieces,
                preview,
                keeper,
            };
            changes.push((element.id.clone(), Some(entry)));
        }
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

    /// Writes the cut: each element the sweep touched becomes its pieces, as one step.
    ///
    /// One piece is the element — it keeps the id (`resolve_pieces` says which) — and the
    /// others are new elements placed directly above it, so the pieces sit where the
    /// element sat in the stack. They are in its group and its frame because they are
    /// copies of it, and the frame is kept as copied rather than judged again by where
    /// each piece landed. An element the sweep covered entirely is deleted, with its
    /// label, exactly as the eraser deletes in Object mode.
    pub(super) fn commit_cut(&mut self) {
        let mut session = std::mem::take(&mut self.cutting);
        if session.is_empty() {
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
            self.free_label_of_cut_shape(&id);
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
        if !self.cutting.is_empty() {
            self.cutting = CutSession::default();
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
    /// points)`, sorted by id. Empty between sweeps. For tests and the debug snapshot.
    pub fn cut_preview(&self) -> Vec<(String, usize, usize)> {
        let mut preview: Vec<(String, usize, usize)> = self
            .cutting
            .entries
            .iter()
            .map(|(id, entry)| {
                let points = entry.pieces.iter().map(|piece| piece.points.len()).sum();
                (id.clone(), entry.pieces.len(), points)
            })
            .collect();
        preview.sort();
        preview
    }
}
